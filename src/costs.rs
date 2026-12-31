//! What omp sessions spent. omp writes the price of every answer into its logs; days are cut into quarters of an hour,
//! because every time zone's midnight begins one.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use memchr::memmem::Finder;
use serde::Deserialize;

use crate::logs::{Reader, Tail, child_logs};
use crate::model::sum;
use crate::{clock, json, paths};

const QUARTER: i64 = 900;

/// What every session together spent, for the last two days.
#[derive(Default)]
pub struct Ledger {
    quarters: HashMap<i64, f64>,
    seen: HashMap<i64, HashSet<u64>>,
    since: i64,
}

impl Ledger {
    pub fn new() -> Ledger {
        let mut ledger = Ledger::default();
        ledger.roll();
        ledger
    }

    /// Forget what is over.
    fn roll(&mut self) {
        self.since = (clock::now() as i64 - 2 * 86400).div_euclid(QUARTER);
        self.quarters.retain(|at, _| *at >= self.since);
        self.seen.retain(|at, _| *at >= self.since);
    }

    fn add(&mut self, key: u64, at: i64, usd: f64) {
        // A forked session repeats its parent's records.
        if at >= self.since && self.seen.entry(at).or_default().insert(key) {
            *self.quarters.entry(at).or_default() += usd;
        }
    }

    pub fn total(&self, since: i64) -> f64 {
        sum(self.quarters.iter().filter(|(at, _)| **at >= since / QUARTER).map(|(_, usd)| *usd))
    }

    /// 24 sums, by the hour on the user's clock.
    pub fn by_hour(&self, since: i64) -> Vec<f64> {
        let mut out = vec![0.0; 24];
        for (at, usd) in self.quarters.iter().filter(|(at, _)| **at >= since / QUARTER) {
            out[clock::local(at * QUARTER).hour as usize] += usd;
        }
        out
    }
}

/// What one log spent, by quarter of an hour.
#[derive(Default)]
struct Spent {
    quarters: HashMap<i64, f64>,
    /// When the session began. One that goes on with a copy of another has that one's answers too, which it has not paid for.
    begun: i64,
    lines: u8,
}

#[derive(Deserialize)]
struct Cost {
    total: Option<f64>,
}
#[derive(Deserialize)]
struct Usage {
    cost: Option<Cost>,
}
#[derive(Deserialize)]
struct Message {
    usage: Option<Usage>,
}
#[derive(Deserialize)]
struct Record<'a> {
    #[serde(borrow)]
    id: Option<std::borrow::Cow<'a, str>>,
    #[serde(borrow)]
    timestamp: std::borrow::Cow<'a, str>,
    message: Option<Message>,
    /// Side calls (type model_usage) carry it here.
    usage: Option<Usage>,
}

struct Reading<'a> {
    spent: &'a mut Spent,
    ledger: &'a mut Ledger,
    sign: &'a Finder<'static>,
}

impl Reading<'_> {
    fn count(&mut self, id: &str, timestamp: &str, usd: f64) {
        if !clock::is_stamp(timestamp) || usd == 0.0 {
            return;
        }
        let moment = clock::moment(timestamp);
        let at = moment.div_euclid(QUARTER);
        let mut key = DefaultHasher::new();
        (id, timestamp).hash(&mut key);
        if moment >= self.spent.begun {
            *self.spent.quarters.entry(at).or_default() += usd;
        }
        self.ledger.add(key.finish(), at, usd);
    }
}

impl Reader for Reading<'_> {
    fn reset(&mut self, _: &Path, _: u64) -> io::Result<u64> {
        *self.spent = Spent::default();
        Ok(0)
    }

    fn add(&mut self, line: &[u8]) {
        // The first line may only have its title.
        if self.spent.lines < 2 {
            self.spent.lines += 1;
            if let Some(d) = json::parse(line).filter(|d| d["type"] == "session") {
                self.spent.begun = json::stamp(&d, "timestamp").map_or(0, clock::moment);
            }
        }
        if self.sign.find(line).is_none() {
            return;
        }
        // Nearly all lines are read without copying a thing; the others are taken apart slowly.
        if let Ok(r) = serde_json::from_slice::<Record>(line) {
            let usage = r.message.and_then(|m| m.usage).filter(|u| u.cost.is_some()).or(r.usage);
            let usd = usage.and_then(|u| u.cost).and_then(|c| c.total).unwrap_or(0.0);
            self.count(r.id.as_deref().unwrap_or(""), &r.timestamp, usd);
        } else if let Some(d) = json::parse(line) {
            let usage = if json::is_some(&d["message"]["usage"]) { &d["message"]["usage"] } else { &d["usage"] };
            self.count(&json::text(&d["id"]), json::str_of(&d, "timestamp"), usage["cost"]["total"].as_f64().unwrap_or(0.0));
        }
    }
}

/// The costs of all sessions looked at so far.
pub struct Costs {
    logs: HashMap<PathBuf, (Tail, Spent)>,
    ledger: Ledger,
    sign: Finder<'static>,
    scanned: Option<f64>,
}

impl Default for Costs {
    fn default() -> Costs {
        Costs { logs: HashMap::new(), ledger: Ledger::new(), sign: Finder::new(b"\"usage\""), scanned: None }
    }
}

impl Costs {
    /// What a session spent, and what its subagents did: (all, since then) in dollars.
    pub fn of_session(&mut self, own: &[PathBuf], subagents: &[PathBuf], since: i64) -> [(f64, f64); 2] {
        let its = self.spent(own, since, 0);
        let begun = own.iter().filter_map(|path| Some(self.logs.get(path)?.1.begun)).min().unwrap_or(0);
        [its, self.spent(subagents, since, begun)]
    }

    /// (all, since then) in dollars, of these logs, without the copies of what was there before `begun`.
    fn spent(&mut self, paths: &[PathBuf], since: i64, begun: i64) -> (f64, f64) {
        let (mut all, mut lately) = (0.0, 0.0);
        for path in paths {
            let (tail, spent) = self.logs.entry(path.clone()).or_insert_with(|| (Tail::new(path.clone()), Spent::default()));
            let mut reading = Reading { spent, ledger: &mut self.ledger, sign: &self.sign };
            if tail.update(&mut reading).is_ok() && (spent.begun == 0 || spent.begun >= begun) {
                all += sum(spent.quarters.values().copied());
                lately += sum(spent.quarters.iter().filter(|(at, _)| **at >= since / QUARTER).map(|(_, usd)| *usd));
            }
        }
        (all, lately)
    }

    /// Dollars of every omp session on this computer since midnight, and by hour; once a minute it also reads the sessions
    /// that nobody lists.
    pub fn of_all(&mut self, omp: &[PathBuf], midnight: i64) -> (f64, Vec<f64>) {
        if self.scanned.is_none_or(|at| clock::mono() - at > 60.0) {
            self.scanned = Some(clock::mono());
            for folder in omp.iter().flat_map(|omp| paths::entries(omp.join("sessions"))) {
                self.spent(&changed_since(&folder, midnight), midnight, 0);
            }
            self.ledger.roll();
            // So that weeks of running do not add up.
            let now = clock::mono();
            self.logs.retain(|_, (tail, _)| now - tail.used <= 900.0);
        }
        (self.ledger.total(midnight), self.ledger.by_hour(midnight))
    }
}

/// The logs in a folder that may say something about today.
fn changed_since(folder: &Path, midnight: i64) -> Vec<PathBuf> {
    let changed = |path: &Path| {
        fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|at| Some(at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64))
    };
    let mut found = indexmap::IndexSet::new();
    for path in paths::entries(folder) {
        let Some(at) = changed(&path) else { continue };
        if path.extension().is_some_and(|e| e == "jsonl") {
            if at >= midnight {
                found.extend(child_logs(&path.with_extension("")));
                found.insert(path);
            }
        } else if at >= midnight - 172_800 && path.is_dir() {
            // A subagent may work on while its parent rests.
            found.extend(child_logs(&path).into_iter().filter(|p| changed(p).is_some_and(|at| at >= midnight)));
        }
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, lines: &[String]) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    fn answer(id: &str, at: &str, usd: f64) -> String {
        format!(
            r#"{{"type":"message","id":"{id}","timestamp":"{at}","message":{{"role":"assistant","usage":{{"cost":{{"total":{usd}}}}}}}}}"#
        )
    }

    #[test]
    fn subagents_side_calls_and_forks_count_once() {
        let folder = std::env::temp_dir().join(format!("whodo-costs-{}", std::process::id()));
        let now = clock::now() as i64;
        let (at, later) = (clock::stamp_of(now - 20) + ".000Z", clock::stamp_of(now - 5) + ".000Z");
        let side = format!(
            r#"{{"type":"model_usage","id":"side","timestamp":"{at}","message":{{"usage":{{}}}},"usage":{{"cost":{{"total":0.25}}}}}}"#
        );
        let odd = format!(r#"{{"id":7,"timestamp":"{at}","message":{{"usage":{{"cost":{{"total":0.5,"x":"\ud83d"}}}}}}}}"#);
        let wrong =
            [r#"{"timestamp":"9999","usage":{"cost":{"total":100}}}"#.into(), r#"{"timestamp":5,"usage":{"cost":{"total":100}}}"#.into()];
        let main = write(folder.join("s.jsonl"), &[&[answer("a", &at, 1.0), side, odd][..], &wrong[..]].concat());
        write(folder.join("s/Child.jsonl"), &[answer("b", &at, 2.0)]);
        write(folder.join("s/Child/Child.Grandchild.jsonl"), &[answer("c", &at, 4.0)]);
        write(folder.join("s/changes.jsonl"), &[answer("d", &at, 100.0)]); // not an agent
        // What it has from the other one was paid for there, by its subagents too.
        let title = r#"{"type":"title","title":"Pay"}"#.to_owned();
        let begins = |ago: i64| format!(r#"{{"type":"session","timestamp":"{}.000Z"}}"#, clock::stamp_of(now - ago));
        let fork = write(folder.join("fork.jsonl"), &[title.clone(), begins(10), answer("a", &at, 1.0), answer("e", &later, 8.0)]);
        write(folder.join("fork/Child.jsonl"), &[title.clone(), begins(30), answer("b", &at, 2.0)]);
        write(folder.join("fork/Later.jsonl"), &[title, begins(6), answer("f", &later, 16.0)]);
        let mut costs = Costs::default();
        let children = child_logs(&folder.join("s"));
        assert_eq!(children.len(), 2);
        let main = std::slice::from_ref(&main);
        assert_eq!(costs.of_session(main, &children, 0).map(|(all, _)| all), [1.75, 6.0]);
        costs.of_session(main, &[], 0); // reading again adds nothing
        assert_eq!(costs.of_session(&[fork], &child_logs(&folder.join("fork")), 0).map(|(all, _)| all), [8.0, 16.0]);
        assert_eq!(costs.ledger.total(0), 31.75); // what both have is counted once
        assert_eq!(costs.ledger.by_hour(0).iter().sum::<f64>(), 31.75);
        assert_eq!(costs.of_session(main, &[], now + 900)[0], (1.75, 0.0));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn old_days_are_forgotten() {
        let mut ledger = Ledger::new();
        let day = clock::now() as i64 / QUARTER;
        ledger.since = 0;
        ledger.add(1, day - 3 * 96, 5.0);
        ledger.add(2, day, 1.0);
        ledger.roll();
        assert_eq!((ledger.total(0), ledger.seen.len()), (1.0, 1));
    }
}
