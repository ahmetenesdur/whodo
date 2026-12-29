//! How much of the user's subscriptions is used.

use serde_json::Value;

use crate::json::{is_some, list, str_of, text};
use crate::model::{Account, Provider, Window, sum};
use crate::text::titled;

const PROVIDERS: [(&str, &str); 2] = [("anthropic", "Claude"), ("openai-codex", "Codex")];

/// From omp's usage report. Balances and other limits without a share or a length are left out.
pub fn of_report(report: &Value, now: f64) -> Vec<Provider> {
    let mut found: Vec<Provider> = vec![];
    for r in list(&report["reports"]) {
        let windows: Vec<Window> = list(&r["limits"]).filter_map(|limit| window(limit, now)).collect();
        let provider = str_of(r, "provider");
        if windows.is_empty() || provider.is_empty() {
            continue;
        }
        let name = name_of(provider);
        let facts = &r["metadata"];
        let either = |one: &str, two: &str| text(if is_some(&facts[one]) { &facts[one] } else { &facts[two] });
        let account = Account {
            name: either("email", "accountId").split('@').next().unwrap_or("").into(),
            plan: either("subscriptionPlan", "planType"),
            windows,
        };
        match found.iter_mut().find(|p| p.name == name) {
            Some(p) => p.accounts.push(account),
            None => found.push(Provider { name, accounts: vec![account] }),
        }
    }
    found.sort_by_key(|p| (PROVIDERS.iter().position(|(_, name)| *name == p.name).unwrap_or(PROVIDERS.len()), p.name.clone()));
    found
}

/// The name of a provider, from the one that omp has for it.
pub fn name_of(provider: &str) -> String {
    let known = PROVIDERS.iter().find(|(id, _)| *id == provider);
    known.map_or_else(|| titled(&provider.replace('-', " ")), |(_, name)| name.to_string())
}

fn window(limit: &Value, now: f64) -> Option<Window> {
    let used = limit["amount"]["usedFraction"].as_f64()?;
    let length = limit["window"]["durationMs"].as_f64().filter(|ms| *ms != 0.0)?;
    let resets = limit["window"]["resetsAt"].as_f64().unwrap_or(0.0) / 1000.0;
    let over = 0.0 < resets && resets <= now;
    Some(Window {
        key: length as i64 / 1000,
        tier: text(&limit["scope"]["tier"]),
        used: if over { 0.0 } else { 100.0 * used },
        resets: if over { 0.0 } else { resets },
    })
}

/// A kind of window of all accounts of a provider together.
#[derive(Clone, Debug, PartialEq)]
pub struct Together {
    pub key: i64,
    pub tier: String,
    /// In percent, on average, and of the account that has used most of it.
    pub used: f64,
    pub most: f64,
    /// When one of the fullest is reset next; 0 if that is not known.
    pub resets: f64,
}

/// When an agent goes on that may take any account, if each of them has used up a window that `matters` to it: 0 if that is not
/// known. None if one has room.
pub fn used_up(provider: &Provider, matters: impl Fn(&str) -> bool) -> Option<f64> {
    let free_at = |account: &Account| {
        let full = account.windows.iter().filter(|w| w.used > 99.0 && matters(&w.tier));
        full.map(|w| if w.resets == 0.0 { f64::INFINITY } else { w.resets }).max_by(f64::total_cmp)
    };
    let all: Option<Vec<f64>> = provider.accounts.iter().map(free_at).collect();
    all?.into_iter().min_by(f64::total_cmp).map(|at| if at.is_finite() { at } else { 0.0 })
}

/// Short windows first.
pub fn together(provider: &Provider) -> Vec<Together> {
    let all = || provider.accounts.iter().flat_map(|a| &a.windows);
    let mut kinds: Vec<(i64, &String)> = all().map(|w| (w.key, &w.tier)).collect();
    kinds.sort();
    kinds.dedup();
    kinds
        .into_iter()
        .map(|(key, tier)| {
            let same: Vec<&Window> = all().filter(|w| w.key == key && w.tier == *tier).collect();
            let next = same.iter().filter(|w| w.resets != 0.0 && w.used >= 90.0).map(|w| w.resets).min_by(f64::total_cmp);
            let used = sum(same.iter().map(|w| w.used.min(100.0))) / same.len() as f64;
            let most = same.iter().map(|w| w.used.min(100.0)).fold(0.0, f64::max);
            Together { key, tier: tier.clone(), used, most, resets: next.unwrap_or(0.0) }
        })
        .collect()
}

/// Whether two machines tell about the same account: 0 for two accounts, else more for more windows in common. It is the same if
/// one of its windows is reset at the same time, unless the names tell otherwise: they are the first letters, as many as omp
/// needs to tell them apart.
fn fit(a: &Account, b: &Account) -> usize {
    let (one, two) = (a.name.trim_end_matches('*'), b.name.trim_end_matches('*'));
    if !one.starts_with(two) && !two.starts_with(one) {
        return 0;
    }
    let twins = a.windows.iter().flat_map(|v| b.windows.iter().map(move |w| (v, w))).filter(|(v, w)| (v.key, &v.tier) == (w.key, &w.tier));
    let told: Vec<bool> =
        twins.filter(|(v, w)| v.resets != 0.0 && w.resets != 0.0).map(|(v, w)| (v.resets - w.resets).abs() < 120.0).collect();
    let named = a.name == b.name;
    match told.iter().filter(|same| **same).count() {
        0 if told.is_empty() => usize::from(named && a.plan == b.plan),
        0 => 0,
        n => 2 * n + usize::from(named),
    }
}

/// Which of the `known` accounts are which of those that a machine tells, as (known, told). It tells every account once, so each of
/// the known ones is at most one of them; the best fit first.
fn matches(known: &[Account], told: &[Account]) -> Vec<(usize, usize)> {
    let mut pairs: Vec<(usize, usize, usize)> = vec![];
    for (i, a) in known.iter().enumerate() {
        pairs.extend(told.iter().enumerate().map(|(j, b)| (fit(a, b), i, j)).filter(|(fit, ..)| *fit > 0));
    }
    pairs.sort_by_key(|(fit, ..)| std::cmp::Reverse(*fit));
    let mut same: Vec<(usize, usize)> = vec![];
    for (_, i, j) in pairs {
        if !same.iter().any(|(a, b)| *a == i || *b == j) {
            same.push((i, j));
        }
    }
    same
}

/// The accounts of one machine, with what `all` of them together know about these.
pub fn as_known(own: &[Provider], all: &[Provider]) -> Vec<Provider> {
    let mut own = own.to_vec();
    for p in &mut own {
        let Some(known) = all.iter().find(|known| known.name == p.name) else { continue };
        for (i, j) in matches(&known.accounts, &p.accounts) {
            p.accounts[j] = known.accounts[i].clone();
        }
    }
    own
}

/// Add what another machine tells. The same account shows up on several of them.
pub fn add(all: &mut Vec<Provider>, more: &[Provider]) {
    for p in more {
        let Some(known) = all.iter_mut().find(|known| known.name == p.name) else {
            all.push(p.clone());
            continue;
        };
        let same = matches(&known.accounts, &p.accounts);
        for (i, j) in &same {
            let windows = &mut known.accounts[*i].windows;
            for w in &p.accounts[*j].windows {
                match windows.iter_mut().find(|v| (v.key, &v.tier) == (w.key, &w.tier)) {
                    // Of two reports the later one counts: its window ends later, or more of the same one is used.
                    Some(v) if w.resets - v.resets >= 120.0 || (w.resets - v.resets).abs() < 120.0 && w.used > v.used => *v = w.clone(),
                    Some(_) => {}
                    None => windows.push(w.clone()), // one machine may know a window that the other does not
                }
            }
        }
        let new = p.accounts.iter().enumerate().filter(|(j, _)| !same.iter().any(|(_, known)| known == j));
        known.accounts.extend(new.map(|(_, account)| account.clone()));
    }
}

/// Limits that a log told some time ago: what has been reset since is free again.
pub fn renewed(mut limits: Vec<Provider>, now: f64) -> Vec<Provider> {
    for w in limits.iter_mut().flat_map(|p| &mut p.accounts).flat_map(|a| &mut a.windows) {
        if 0.0 < w.resets && w.resets <= now {
            (w.used, w.resets) = (0.0, 0.0); // when the next one ends is not known
        }
    }
    limits
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(provider: &str, accounts: &[&[(i64, f64, i64)]]) -> Value {
        json!({"reports": accounts.iter().map(|windows| json!({"provider": provider, "metadata": {"email": "me*@x.com", "planType": "Pro"},
            "limits": windows.iter().map(|(hours, used, left)| json!({"window": {"durationMs": hours * 3_600_000, "resetsAt": (1000 + left * 3600) * 1000},
                "amount": {"usedFraction": used}})).collect::<Vec<_>>()})).collect::<Vec<_>>()})
    }

    #[test]
    fn accounts_count_together() {
        let all = of_report(&report("anthropic", &[&[(5, 1.0, 3), (168, 0.5, 9)], &[(5, 0.5, 2)]]), 1000.0);
        assert_eq!((all[0].name.as_str(), all[0].accounts[0].name.as_str(), all[0].accounts.len()), ("Claude", "me*", 2));
        let seen: Vec<(i64, f64, f64)> = together(&all[0]).iter().map(|t| (t.key, t.used, t.resets)).collect();
        assert_eq!(seen, [(18000, 75.0, 11800.0), (604_800, 50.0, 0.0)]);
    }

    #[test]
    fn a_window_that_was_reset_since_is_empty() {
        let all = of_report(&report("openai-codex", &[&[(5, 0.8, 0)]]), 1000.0);
        assert_eq!(all[0].accounts[0].windows[0].used, 0.0);
        let mut kept = of_report(&report("openai-codex", &[&[(5, 0.8, 1)]]), 1000.0);
        kept = renewed(kept, 1000.0); // it is reset an hour later
        assert_eq!(kept[0].accounts[0].windows[0].used, 80.0);
        assert_eq!(renewed(kept, 9999.0)[0].accounts[0].windows[0].used, 0.0);
    }

    #[test]
    fn what_is_no_limit_is_left_out() {
        for limit in [json!({}), json!({"window": {"durationMs": 5}}), json!({"amount": {"usedFraction": 1}}), json!(3)] {
            assert!(of_report(&json!({"reports": [{"provider": "zed", "limits": [limit]}]}), 0.0).is_empty());
        }
        for wrong in [json!(null), json!([1]), json!({"reports": [1, {"limits": 5}]})] {
            assert!(of_report(&wrong, 0.0).is_empty());
        }
    }

    #[test]
    fn machines_share_accounts() {
        let told = |provider, windows: &[&[(i64, f64, i64)]]| of_report(&report(provider, windows), 0.0);
        let mut all = told("anthropic", &[&[(5, 0.5, 3)]]);
        add(&mut all, &told("anthropic", &[&[(5, 0.4, 3)], &[(5, 0.9, 1)]])); // one is known, one is not
        add(&mut all, &told("openai-codex", &[&[(5, 0.1, 1)]]));
        add(&mut all, &told("openai-codex", &[&[(5, 0.1, 1), (168, 0.9, 50)]])); // the same, with a window more
        assert_eq!(all[1].accounts[0].windows.len(), 2);
        assert_eq!(all.iter().map(|p| (p.name.as_str(), p.accounts.len())).collect::<Vec<_>>(), [("Claude", 2), ("Codex", 1)]);
        let named = |name: &str, five: f64| {
            let window = |key, resets| crate::model::Window { key, tier: String::new(), used: 1.0, resets };
            Provider {
                name: "Claude".into(),
                accounts: vec![Account { name: name.into(), plan: "Max".into(), windows: vec![window(5, five), window(7, 9e5)] }],
            }
        };
        let mut all = vec![named("wo*", 1e5)];
        add(&mut all, &[named("ho*", 2e5)]); // both weeks end together, by chance
        add(&mut all, &[named("wor*", 1e5), named("", 1e5)]); // the first again, told in other words
        assert_eq!(all[0].accounts.len(), 2);
        for order in [["wor*", "wom*"], ["wom*", "wor*"]] {
            let mut all = vec![named("wo*", 1e5)];
            let mut two = named(order[0], if order[0] == "wor*" { 1e5 } else { 2e5 });
            two.accounts.extend(named(order[1], if order[1] == "wor*" { 1e5 } else { 2e5 }).accounts);
            add(&mut all, &[two]); // one machine knows two where the other knows one
            assert_eq!(all[0].accounts.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["wo*", "wom*"]);
        }
    }

    #[test]
    fn the_latest_report_of_an_account_counts() {
        let told = |windows: &[(i64, f64, i64)], now: f64| of_report(&report("openai-codex", &[windows]), now);
        // Here Codex was used yesterday, and its short window is over; there it works now.
        let (here, there) = (told(&[(5, 0.12, 1), (168, 0.4, 90)], 9000.0), told(&[(5, 0.95, 5), (168, 0.62, 90)], 9000.0));
        for (one, two) in [(&here, &there), (&there, &here)] {
            let mut all = one.clone();
            add(&mut all, two);
            let seen: Vec<(i64, f64)> = together(&all[0]).iter().map(|t| (t.key, t.used)).collect();
            assert_eq!((all[0].accounts.len(), seen), (1, vec![(18000, 95.0), (604_800, 62.0)]));
        }
    }

    #[test]
    fn providers_keep_their_order() {
        let mut all = report("zed", &[&[(5, 0.1, 1)]]);
        for name in ["openai-codex", "kimi-code", "anthropic"] {
            let more = report(name, &[&[(5, 0.1, 1)]])["reports"][0].clone();
            all["reports"].as_array_mut().unwrap().push(more);
        }
        let names: Vec<String> = of_report(&all, 0.0).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Claude", "Codex", "Kimi Code", "Zed"]);
    }
}
