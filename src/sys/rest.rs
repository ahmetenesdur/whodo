//! When a computer goes to sleep, from what its system tells.

use std::sync::LazyLock;

use regex::Regex;

use crate::model::{Lid, Nap, Rest};

/// A process that keeps the computer awake, and its name.
pub type Waker = (i32, String);

/// macOS, from `pmset -g`, `pmset -g assertions`, `pmset -g batt` and the kernel's own word on the lid.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn of_mac(settings: &str, assertions: &str, battery: &str, lid: &str) -> (Rest, Vec<Waker>) {
    static HOLDS: LazyLock<Regex> = LazyLock::new(|| {
        let kinds =
            "PreventUserIdleSystemSleep|NoIdleSleepAssertion|PreventSystemSleep|PreventUserIdleDisplaySleep|NoDisplaySleepAssertion";
        Regex::new(&format!(r"(?m)^\s*pid (\d+)\((.*?)\): \[[^\]]*\] \S+ ({kinds}) named:")).unwrap()
    });
    static FULL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\t(\d+)%;").unwrap());
    static LEFT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+):(\d\d) remaining").unwrap());
    let value = |name: &str| -> Option<i64> {
        let mut lines = settings.lines().map(str::split_whitespace);
        lines.find_map(|mut words| (words.next() == Some(name)).then(|| words.next()?.parse().ok())?)
    };
    let never = value("SleepDisabled") == Some(1);
    // The display goes off first, and until then the Mac stays awake.
    let nap = match (value("sleep"), value("displaysleep")) {
        _ if never => Nap::Never,
        (Some(0), _) => Nap::Never,
        (Some(_), Some(0)) => Nap::Dark,
        (Some(sleep), Some(display)) => Nap::After(sleep.max(display)),
        _ => Nap::Unknown,
    };
    let told = |name: &str| lid.lines().find_map(|line| line.trim().strip_prefix(name)?.trim_start().strip_prefix('=').map(str::trim));
    // The kernel weighs the display, the power and what programs asked for.
    let lid = match (told("\"AppleClamshellState\""), told("\"AppleClamshellCausesSleep\"")) {
        (Some("No"), Some("Yes")) if !never => Lid::Sleeps,
        (Some("No"), Some("Yes" | "No")) => Lid::Stays,
        (Some("Yes"), _) => Lid::None, // it is closed already
        _ if battery.contains("InternalBattery") => Lid::Unknown,
        _ => Lid::None,
    };
    let on_battery = ["'Battery Power'", "'UPS Power'"].iter().any(|source| battery.contains(source));
    let full = FULL.captures(battery).and_then(|m| m[1].parse().ok()).filter(|_| on_battery);
    let left = LEFT.captures(battery).and_then(|m| Some(60 * m[1].parse::<i64>().ok()? + m[2].parse::<i64>().ok()?));
    // This one counts for nothing on a battery.
    let holds = HOLDS.captures_iter(assertions).filter(|m| !on_battery || &m[3] != "PreventSystemSleep");
    let wakers = holds.filter_map(|m| Some((m[1].parse().ok()?, m[2].to_owned()))).collect();
    (Rest { nap, lid, battery: full.map(|full| (full, left)), held: vec![] }, wakers)
}

/// What Linux tells about sleep; None where nobody tells it.
#[derive(Default)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub struct Linux<'a> {
    /// `loginctl show-session`, which without a session tells the settings, and `systemd-inhibit --list`.
    pub settings: &'a str,
    pub inhibitors: &'a str,
    /// Whether there is a lid.
    pub lid: bool,
    /// Whether something else than systemd may send it to sleep: a desktop, or the computer around a container. And after how
    /// many seconds the desktop does so; 0 is never.
    pub desktop: bool,
    pub desktop_idle: Option<i64>,
    pub battery: Option<(i64, Option<i64>)>,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn of_linux(said: &Linux) -> (Rest, Vec<Waker>) {
    static HOLDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)^(.+?)\s+\d+\s+\S+\s+(\d+)\s+.+?\s((?:(?:shutdown|sleep|idle|handle-[a-z-]+):?)+)\s.*\sblock\s*$").unwrap()
    });
    let value = |name: &str| said.settings.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('=')).unwrap_or("");
    let holds: Vec<(i32, &str, &str)> = HOLDS
        .captures_iter(said.inhibitors)
        .filter_map(|m| Some((m.get(2)?.as_str().parse().ok()?, m.get(1)?.as_str().trim(), m.get(3)?.as_str())))
        .collect();
    let sleeps = |action: &str| !matches!(action, "ignore" | "lock" | "");
    let of_system = match value("IdleAction") {
        "" | "ignore" | "lock" => None,
        _ => Some(span(value("IdleActionUSec")).map_or(Nap::Unknown, |minutes| Nap::After(minutes.max(1)))),
    };
    let is_laptop = said.lid || said.battery.is_some();
    let nap = of_system.unwrap_or(match (said.desktop, said.desktop_idle) {
        _ if said.settings.is_empty() && is_laptop => Nap::Unknown, // without systemd something else may do it
        (false, _) | (_, Some(0)) => Nap::Never,
        (_, Some(seconds)) => Nap::After((seconds / 60).max(1)),
        (_, None) => Nap::Unknown,
    });
    let closed = value("LidClosed") == "yes";
    let elsewhere = holds.iter().any(|(_, _, what)| what.contains("handle-lid-switch")); // the desktop decides by itself
    let lid = match value("HandleLidSwitch") {
        _ if !said.lid || closed => Lid::None,
        "" => Lid::Unknown,
        _ if elsewhere => Lid::Unknown,
        action => {
            let on_power = Some(value("HandleLidSwitchExternalPower")).filter(|action| !action.is_empty());
            let action = match (value("Docked"), value("OnExternalPower")) {
                ("yes", _) => value("HandleLidSwitchDocked"),
                (_, "yes") => on_power.unwrap_or(action),
                _ => action,
            };
            if sleeps(action) { Lid::Sleeps } else { Lid::Stays }
        }
    };
    // A desktop has its own mind about who is idle; that the computer must not sleep holds for all.
    let systemd = matches!(nap, Nap::After(_)) && of_system.is_some();
    let wakers = holds.iter().filter(|(_, _, what)| what.split(':').any(|what| what == "sleep" || systemd && what == "idle"));
    (Rest { nap, lid, battery: said.battery, held: vec![] }, wakers.map(|(pid, who, _)| (*pid, who.to_string())).collect())
}

/// Minutes in systemd's `1h 30min`; None for `infinity`.
fn span(text: &str) -> Option<i64> {
    let mut seconds = 0.0;
    for part in text.split_whitespace() {
        let at = part.find(|c: char| c.is_ascii_alphabetic())?;
        let unit = match &part[at..] {
            "d" | "day" => 86400.0,
            "h" => 3600.0,
            "min" => 60.0,
            "s" => 1.0,
            "ms" => 0.001,
            _ => return None,
        };
        seconds += part[..at].parse::<f64>().ok()? * unit;
    }
    Some((seconds / 60.0) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = "System-wide power settings:\n SleepDisabled\t\t0\nCurrently in use:\n standby              1\n sleep                1 (sleep prevented by 19.8.16, powerd)\n displaysleep         10\n";
    const ON_POWER: &str = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=23003235)\t100%; charged; 0:00 remaining present: true\n";
    const LAPTOP: &str =
        "  |   \"AppleClamshellCausesSleep\" = Yes\n      \"AppleClamshellState\" = No\n      \"AppleClamshellCausesSleep\" = Yes\n";

    #[test]
    fn a_mac() {
        let assertions = "Listed by owning process:\n   pid 55430(19.8.16): [0x0001537f000192a5] 00:00:56 PreventUserIdleSystemSleep named: \"omp agent session\"  \n   \
             pid 402(bluetoothd): [0x0000f36d0009a225] 06:50:50 UserIsActive named: \"Bluetooth LE HID Activity\"  \n   \
             pid 77(Some App (x)): [0x1] 24:08:42 NoDisplaySleepAssertion named: \"Playing: a (b)\"  \n\tDetails: more\n";
        let (rest, wakers) = of_mac(SETTINGS, assertions, ON_POWER, LAPTOP);
        assert_eq!(rest, Rest { nap: Nap::After(10), lid: Lid::Sleeps, battery: None, held: vec![] });
        assert_eq!(wakers, [(55430, "19.8.16".to_owned()), (77, "Some App (x)".to_owned())]);
        let nap = |from: &str, to: &str| of_mac(&SETTINGS.replace(from, to), "", ON_POWER, LAPTOP).0;
        assert_eq!(nap("sleep                1 ", "sleep                0 ").nap, Nap::Never);
        assert_eq!(nap("displaysleep         10", "displaysleep         0").nap, Nap::Dark);
        let disabled = nap("SleepDisabled\t\t0", "SleepDisabled\t\t1");
        assert_eq!((disabled.nap, disabled.lid), (Nap::Never, Lid::Stays));
        // With a display and power; closed already; a Mac without a lid; nothing that is understood.
        let lid = |text: &str| of_mac(SETTINGS, "", ON_POWER, text).0.lid;
        assert_eq!(lid(&LAPTOP.replace("Sleep\" = Yes", "Sleep\" = No")), Lid::Stays);
        assert_eq!(lid(&LAPTOP.replace("State\" = No", "State\" = Yes")), Lid::None);
        assert_eq!((lid(""), of_mac(SETTINGS, "", "Now drawing from 'AC Power'\n", "").0.lid), (Lid::Unknown, Lid::None));
        assert_eq!(of_mac("", "", "", "").0, Rest::default());
        let battery = |text: &str| of_mac(SETTINGS, "", text, "").0.battery;
        let line = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t64%; discharging; 3:12 remaining present: true\n";
        assert_eq!(battery(line), Some((64, Some(192))));
        assert_eq!(battery(&line.replace("3:12 remaining", "(no estimate)")), Some((64, None)));
        assert_eq!(battery(&line.replace("'Battery Power'", "'UPS Power'")), Some((64, Some(192))));
        // `caffeinate -s` helps only with power.
        let of = |battery: &str| of_mac(SETTINGS, "   pid 5(caffeinate): [0x1] 00:00:01 PreventSystemSleep named: \"x\"\n", battery, "").1;
        assert_eq!((of(ON_POWER).len(), of(line).len()), (1, 0));
    }

    #[test]
    fn a_linux() {
        let laptop = "HandleLidSwitch=suspend\nHandleLidSwitchExternalPower=\nHandleLidSwitchDocked=ignore\nIdleAction=ignore\nIdleActionUSec=30min\nLidClosed=no\nOnExternalPower=yes\nDocked=no\n";
        let inhibitors = "NetworkManager 0 root 834 NetworkManager sleep NetworkManager needs to turn off networks delay\nomp agent 1000 me 4242 omp idle Working block\nupdates 0 root 7 Isolated Web Co shutdown:sleep Updating block\n";
        let of = |settings: &str, inhibitors: &str, desktop: bool, idle: Option<i64>| {
            of_linux(&Linux { settings, inhibitors, lid: true, desktop, desktop_idle: idle, battery: None })
        };
        let (rest, wakers) = of(laptop, inhibitors, false, None);
        // systemd listens to who says that somebody is at work, a desktop maybe not.
        assert_eq!((rest.nap, rest.lid, wakers), (Nap::Never, Lid::Sleeps, vec![(7, "updates".to_owned())]));
        let suspends = laptop.replace("IdleAction=ignore", "IdleAction=suspend");
        assert_eq!(of(&suspends, inhibitors, false, None).1.len(), 2);
        assert_eq!(of(laptop, "", true, None).0.nap, Nap::Unknown);
        assert_eq!((of(laptop, "", true, Some(0)).0.nap, of(laptop, "", true, Some(900)).0.nap), (Nap::Never, Nap::After(15)));
        assert_eq!(of(&laptop.replace("IdleAction=ignore", "IdleAction=suspend"), "", false, None).0.nap, Nap::After(30));
        let lid = |from: &str, to: &str| of(&laptop.replace(from, to), "", false, None).0.lid;
        assert_eq!(lid("ExternalPower=\n", "ExternalPower=ignore\n"), Lid::Stays);
        assert_eq!((lid("Docked=no", "Docked=yes"), lid("LidClosed=no", "LidClosed=yes")), (Lid::Stays, Lid::None));
        assert_eq!(
            of(laptop, "PowerDevil 1000 me 99 org_kde_powerde handle-power-key:handle-lid-switch KDE handles it block", true, None).0.lid,
            Lid::Unknown
        );
        // A server without systemd, and a laptop without it.
        assert_eq!(of_linux(&Linux::default()).0, Rest { nap: Nap::Never, ..Rest::default() });
        assert_eq!(of("", "", false, None).0.lid, Lid::Unknown);
        assert_eq!((span("1h 30min"), span("infinity"), span("90s")), (Some(90), None, Some(1)));
    }
}
