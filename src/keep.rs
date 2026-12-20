//! The keeper: the one part that stays on, on the head. A small script run as the owner's
//! own service there writes one line a minute (tokens, watts, what runs) and brings the
//! model back after a power cut. The app installs it when asked, reads what it wrote, and
//! says whether a start should come back. Without it the rack works the same; only the
//! history and the coming back are missing.

use crate::engine::{on_head, safe};
use crate::prep::output;
use crate::rack::Device;
use std::sync::{Arc, Mutex};

const SCRIPT: &str = include_str!("spark/keeper.sh");
const UNIT: &str = "[Unit]\nDescription=Orbit app: history, and the model back after a power cut\n\n[Service]\nExecStart=/bin/bash %h/.orbit-app/keeper.sh\nRestart=always\nRestartSec=30\n\n[Install]\nWantedBy=default.target\n";

/// One of the keeper's lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub at: i64,
    pub ready: bool,
    /// Tokens written and read since the engine started.
    pub out: f64,
    pub read: f64,
    pub watts: f32,
    /// The rack at the wall, where a meter measures it.
    pub wall: Option<f32>,
}

/// One day of the history, added up on the head (the whole history is too long to fetch).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Day {
    /// Days since 1970 in the head's own time zone.
    pub day: i64,
    pub written: f64,
    pub read: f64,
    /// Energy of the graphics cards, in kWh.
    pub kwh: f64,
    /// Minutes a model was ready, and minutes the keeper wrote down at all.
    pub ready: f64,
    pub minutes: f64,
    /// The rack's energy at the wall in kWh, and the minutes a meter measured it.
    pub wall: f64,
    pub wall_minutes: f64,
}

impl Day {
    /// Whether a meter measured this day (all of it or a part).
    pub fn measured(&self) -> bool {
        self.wall_minutes > 0.0
    }
}

/// What a stretch of days used: what a meter measured at the wall, and for the minutes it did
/// not (before there was one, or while it did not answer) the graphics cards' energy plus the
/// owner's estimate for the rest.
pub fn kwh(days: &[Day], other_watts: f32) -> f64 {
    days.iter()
        .map(|d| {
            let estimate = d.kwh + other_watts as f64 * d.minutes / 60.0 / 1000.0;
            let measured = if d.minutes > 0.0 { (d.wall_minutes / d.minutes).clamp(0.0, 1.0) } else { 0.0 };
            d.wall + estimate * (1.0 - measured)
        })
        .sum()
}

/// Only what a meter measured at the wall, over every day written down: its kWh, and the first day
/// it measured (None before there was a meter). No estimate is in it: minutes the meter did not
/// answer, and the days before it, are left out, not guessed.
pub fn measured(days: &[Day]) -> (f64, Option<i64>) {
    let from = days.iter().filter(|d| d.wall_minutes > 0.0).map(|d| d.day).min();
    (days.iter().filter(|d| d.wall_minutes > 0.0).map(|d| d.wall).sum(), from)
}

#[derive(Clone, Debug, Default)]
pub struct Keep {
    pub looking: bool,
    pub installed: bool,
    /// Whether a start is to come back after a power cut, and the start that would.
    pub comeback: bool,
    pub wanted: String,
    pub lines: Vec<Line>,
    /// Every day written down so far (the last 400), and the head's offset from UTC in seconds.
    pub days: Vec<Day>,
    pub zone: i64,
    /// What measures the rack at the wall, if anything does.
    pub meter: Option<crate::meter::Meter>,
    pub doing: Option<String>,
    pub said: Option<String>,
}

/// What a stretch of the history adds up to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sum {
    pub written: f64,
    pub read: f64,
    /// Energy of the graphics cards, in kWh.
    pub kwh: f64,
    /// Minutes a model was ready.
    pub ready: f64,
}

pub type Shared = Arc<Mutex<Keep>>;

fn parse(text: &str) -> Vec<Line> {
    text.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            Some(Line { at: w.first()?.parse().ok()?, ready: *w.get(1)? == "1", out: w.get(3)?.parse().ok()?, read: w.get(4)?.parse().ok()?, watts: w.get(5)?.parse().ok()?, wall: w.get(6).and_then(|x| x.parse().ok()) })
        })
        .collect()
}

/// Adds up the lines from `from` on. The counters start again with every engine start, so a
/// reading adds what its counter grew by since the last reading, or its whole value when it fell.
/// A minute without a reading (no model ready, or Vade busy and its status not had: the keeper
/// writes 0 then) is no reading: the counter is not taken as started again, and counted twice,
/// when the next minute has it back.
pub fn sum(lines: &[Line], from: i64) -> Sum {
    let mut s = Sum::default();
    let Some(first) = lines.first() else { return s };
    let reading = |l: &Line, v: f64| (l.ready && v > 0.0).then_some(v);
    let (mut out, mut read) = (reading(first, first.out).unwrap_or(0.0), reading(first, first.read).unwrap_or(0.0));
    let grew = |before: f64, now: f64| if now >= before { now - before } else { now };
    for pair in lines.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if b.at < a.at {
            continue;
        }
        let counts = b.at >= from;
        if let Some(v) = reading(&b, b.out) {
            if counts {
                s.written += grew(out, v);
            }
            out = v;
        }
        if let Some(v) = reading(&b, b.read) {
            if counts {
                s.read += grew(read, v);
            }
            read = v;
        }
        if counts {
            // A gap (the head was off) counts as no more than two minutes.
            let dt = (b.at - a.at).clamp(0, 120) as f64;
            s.kwh += b.watts as f64 * dt / 3_600_000.0;
            if b.ready {
                s.ready += dt / 60.0;
            }
        }
    }
    s
}

/// The keeper's state, the last two days line by line, and every day added up. The day sums
/// follow the same rules as `sum`: a counter that fell started again, a gap counts two minutes at most.
/// The wall's watts (the seventh column, "-" without a meter) are added up like the cards'. A gap
/// longer than two minutes with the plug's counter (the eighth column) at both ends counts what
/// the plug measured in it, all of it, and the gap's minutes as measured.
const ASK: &str = r#"H=${ORBIT_APP_HISTORY:-$HOME/.orbit-app/history}
systemctl --user is-active orbit-app-keeper.service 2>/dev/null | sed "s/^/active=/"
test -f ~/.orbit-app/comeback && echo comeback=1
echo "wanted=$(cat ~/.orbit-app/wanted 2>/dev/null)"
OFF=$(date +%z | awk '{ s = (substr($0, 1, 1) == "-") ? -1 : 1; print s * (substr($0, 2, 2) * 3600 + substr($0, 4, 2) * 60) }')
echo "zone=$OFF"
echo ==
tail -n 2900 "$H" 2>/dev/null
echo ==
awk -v off="$OFF" 'NR == 1 { po = ($2 == 1 && $4 > 0) ? $4 + 0 : 0; pi = ($2 == 1 && $5 > 0) ? $5 + 0 : 0 } NR > 1 && $1 >= pa { d = int(($1 + off) / 86400); if ($2 == 1 && $4 > 0) { w[d] += ($4 >= po ? $4 - po : $4); po = $4 + 0 } if ($2 == 1 && $5 > 0) { r[d] += ($5 >= pi ? $5 - pi : $5); pi = $5 + 0 } dt = $1 - pa; if (dt > 120) dt = 120; k[d] += $6 * dt / 3600000; m[d] += dt / 60; if ($2 == 1) y[d] += dt / 60; if (NF >= 7 && $7 != "-") { if ($1 - pa > 120 && NF >= 8 && $8 != "-" && pc != "" && $8 + 0 >= pc) { g = ($1 - pa) / 60; wk[d] += $8 - pc; wm[d] += g; m[d] += g - dt / 60 } else { wk[d] += $7 * dt / 3600000; wm[d] += dt / 60 } } } { pa = $1; pc = (NF >= 8 && $8 != "-") ? $8 + 0 : "" } END { for (d in m) print d, w[d] + 0, r[d] + 0, k[d] + 0, y[d] + 0, m[d], wk[d] + 0, wm[d] + 0 }' "$H" 2>/dev/null | sort -n
true"#;

fn parse_days(text: &str) -> Vec<Day> {
    text.lines()
        .filter_map(|l| {
            let w: Vec<f64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            // Six numbers from an older keeper's sums, eight with the wall.
            matches!(w.len(), 6 | 8).then(|| Day { day: w[0] as i64, written: w[1], read: w[2], kwh: w[3], ready: w[4], minutes: w[5], wall: w.get(6).copied().unwrap_or(0.0), wall_minutes: w.get(7).copied().unwrap_or(0.0) })
        })
        .collect()
}

/// The keeper as it was installed while the app was called vade-app: its history and settings
/// move to ~/.orbit-app, and it runs again under the new name. Once, and only when the new
/// one is not there yet.
fn move_old(head: &Device) {
    const OLD: &str = r#"[ -f ~/.config/systemd/user/vade-app-keeper.service ] && [ ! -f ~/.config/systemd/user/orbit-app-keeper.service ] && echo old; true"#;
    if !output(&mut on_head(head, OLD), None).unwrap_or_default().contains("old") {
        return;
    }
    let put = |file: &str, body: &str| output(&mut on_head(head, &format!("mkdir -p ~/.orbit-app ~/.config/systemd/user && cat > {file}")), Some(body.as_bytes()));
    let _ = put("~/.orbit-app/keeper.sh", SCRIPT).and_then(|_| put("~/.config/systemd/user/orbit-app-keeper.service", UNIT)).and_then(|_| {
        output(&mut on_head(head, "for f in history sparks comeback wanted comebacks comeback.log; do [ -e ~/.vade-app/$f ] && [ ! -e ~/.orbit-app/$f ] && cp -p ~/.vade-app/$f ~/.orbit-app/$f; done; systemctl --user disable --now vade-app-keeper.service 2>/dev/null; rm -f ~/.config/systemd/user/vade-app-keeper.service; systemctl --user daemon-reload; systemctl --user enable --now orbit-app-keeper.service 2>&1; true"), None)
    });
}

/// An installed keeper runs this Orbit's script: one written by an older Orbit is replaced, and
/// the keeper started again with it.
fn renew(head: &Device) {
    const INSTALLED: &str = r#"[ -f ~/.config/systemd/user/orbit-app-keeper.service ] && cat ~/.orbit-app/keeper.sh 2>/dev/null; true"#;
    let Ok(now) = output(&mut on_head(head, INSTALLED), None) else { return };
    if now.trim().is_empty() || now == SCRIPT {
        return;
    }
    if output(&mut on_head(head, "cat > ~/.orbit-app/keeper.sh.new && mv ~/.orbit-app/keeper.sh.new ~/.orbit-app/keeper.sh"), Some(SCRIPT.as_bytes())).is_ok() {
        let _ = output(&mut on_head(head, "systemctl --user restart orbit-app-keeper.service 2>&1; true"), None);
        crate::note::note("the keeper on the head runs this Orbit's script now");
    }
}

fn read(shared: &Shared, head: &Device) {
    move_old(head);
    renew(head);
    let said = output(&mut on_head(head, &format!("{}\n{ASK}", crate::meter::LOOK)), None).unwrap_or_default();
    let mut parts = said.splitn(3, "==\n");
    let (top, history, days) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut k = shared.lock().unwrap();
    k.installed = top.lines().any(|l| l.trim() == "active=active");
    k.comeback = top.contains("comeback=1");
    k.wanted = top.lines().find_map(|l| l.strip_prefix("wanted=")).unwrap_or("").trim().to_string();
    k.zone = top.lines().find_map(|l| l.strip_prefix("zone=")).and_then(|z| z.trim().parse().ok()).unwrap_or(0);
    k.meter = crate::meter::parse(top);
    k.lines = parse(history);
    k.days = parse_days(days);
    k.looking = false;
}

/// Starts reading the keeper's state and the last two days of its history. Reads only.
pub fn look(head: &Device) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(Keep { looking: true, ..Keep::default() }));
    let (out, head) = (shared.clone(), head.clone());
    std::thread::spawn(move || read(&out, &head));
    shared
}

pub(crate) fn job(shared: &Shared, head: &Device, what: &str, work: impl FnOnce() -> Result<String, String> + Send + 'static) {
    {
        let mut k = shared.lock().unwrap();
        (k.doing, k.said) = (Some(what.to_string()), None);
    }
    let (shared, head) = (shared.clone(), head.clone());
    std::thread::spawn(move || {
        let said = work();
        read(&shared, &head);
        let mut k = shared.lock().unwrap();
        k.doing = None;
        k.said = Some(match said {
            Ok(text) => text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Done.").trim().to_string(),
            Err(e) => e,
        });
    });
}

/// Installs the keeper on the head as the owner's own service (no root): the script, the
/// list of Sparks as the head names them, and the unit; then starts it. Keeping it running
/// while nobody is logged in is asked of the system (`loginctl enable-linger`), which may refuse.
pub fn install(shared: &Shared, head: &Device, sparks: Vec<String>) {
    if sparks.is_empty() || !sparks.iter().all(|s| safe(s) && !s.starts_with('@')) {
        shared.lock().unwrap().said = Some("The head does not reach the Sparks yet (see Vade): the keeper needs their names to read their power.".into());
        return;
    }
    let h = head.clone();
    job(shared, head, "Installing the keeper", move || {
        let put = |file: &str, body: &str| output(&mut on_head(&h, &format!("mkdir -p ~/.orbit-app ~/.config/systemd/user && cat > {file}")), Some(body.as_bytes()));
        put("~/.orbit-app/keeper.sh", SCRIPT)?;
        put("~/.orbit-app/sparks", &format!("{}\n", sparks.join("\n")))?;
        put("~/.config/systemd/user/orbit-app-keeper.service", UNIT)?;
        output(&mut on_head(&h, &format!("systemctl --user daemon-reload && systemctl --user enable --now orbit-app-keeper.service 2>&1 && {{ {} && echo \"It runs from now on, even when nobody is logged in.\" || echo \"It runs, but only while you are logged in there: the system did not allow more (loginctl enable-linger).\"; }}", crate::uninstall::LINGER)), None)
    });
}

pub fn remove(shared: &Shared, head: &Device) {
    let h = head.clone();
    job(shared, head, "Removing the keeper", move || output(&mut on_head(&h, "systemctl --user disable --now orbit-app-keeper.service 2>/dev/null; rm -f ~/.config/systemd/user/orbit-app-keeper.service ~/.orbit-app/keeper.sh ~/.orbit-app/sparks ~/.orbit-app/wanted ~/.orbit-app/comeback; systemctl --user daemon-reload; echo \"Removed. The history it wrote stays in ~/.orbit-app/history.\""), None));
}

/// Says whether a start should come back after a power cut.
pub fn comeback(shared: &Shared, head: &Device, on: bool) {
    let h = head.clone();
    job(shared, head, "Saving", move || output(&mut on_head(&h, if on { "mkdir -p ~/.orbit-app && touch ~/.orbit-app/comeback && echo \"The next start is remembered.\"" } else { "rm -f ~/.orbit-app/comeback ~/.orbit-app/wanted && echo \"Nothing comes back by itself.\"" }), None));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_history_is_read_and_added_up() {
        let lines = parse("100 0 - 0 0 10.0\n160 1 m 0 0 100.0\n220 1 m 500 2000 100.0\n280 1 m 800 2500 100.0\nrubbish\n340 1 m 50 10 100.0\n");
        assert_eq!(lines.len(), 5);
        let s = sum(&lines, 0);
        // 500 + 300, then the engine started again: its 50 count whole.
        assert_eq!((s.written, s.read, s.ready), (850.0, 2510.0, 4.0));
        assert!((s.kwh - 4.0 * 100.0 * 60.0 / 3_600_000.0).abs() < 1e-9);
        assert_eq!(sum(&lines, 300).written, 50.0);
        assert!(std::process::Command::new("bash").args(["-n", "-c", SCRIPT]).status().unwrap().success());
        assert!(std::process::Command::new("bash").args(["-n", "-c", ASK]).status().unwrap().success());
        let days = parse_days("20789 850 2510 0.5 240 1440\nrubbish\n20790 0 0 0.1 0 720\n");
        assert_eq!(days.len(), 2);
        // 0.6 kWh of the cards, plus 100 W for 36 hours of writing.
        assert!((kwh(&days, 100.0) - (0.6 + 3.6)).abs() < 1e-9);
    }

    #[test]
    fn in_all_counts_only_what_the_wall_meter_measured() {
        // A day before the meter (cards only), a day it measured half of, a day it measured whole.
        let days = parse_days("20789 0 0 2.0 0 1440 0 0\n20790 0 0 1.0 0 1440 3.0 720\n20791 0 0 1.0 0 1440 6.5 1440\n");
        let (kwh, from) = measured(&days);
        assert!((kwh - 9.5).abs() < 1e-9, "{kwh}");
        assert_eq!(from, Some(20790));
        assert_eq!(measured(&days[..1]), (0.0, None));
    }

    #[test]
    fn the_wall_is_counted_where_a_meter_measured() {
        // Two minutes without a meter (100 W of cards), then two at the wall (300 W).
        let text = "0 1 m 0 0 100\n60 1 m 0 0 100\n120 1 m 0 0 100 -\n180 1 m 0 0 100 300\n240 1 m 0 0 100 300\n";
        assert_eq!(parse(text).iter().map(|l| l.wall).collect::<Vec<_>>(), vec![None, None, None, Some(300.0), Some(300.0)]);
        let dir = std::env::temp_dir().join(format!("orbit-app-wall-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("history");
        std::fs::write(&file, text).unwrap();
        let out = std::process::Command::new("bash").args(["-c", ASK]).env("ORBIT_APP_HISTORY", &file).env("TZ", "UTC").output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        let days = parse_days(said.rsplit("==\n").next().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(days.len(), 1, "{said}");
        let d = days[0];
        assert!((d.wall - 300.0 * 120.0 / 3_600_000.0).abs() < 1e-6 && d.wall_minutes == 2.0 && d.minutes == 4.0 && d.measured());
        // Half the day measured: the wall for that half, the estimate (cards + 50 W) for the other.
        let cards = 100.0 * 240.0 / 3_600_000.0;
        let estimate = cards + 50.0 * 4.0 / 60.0 / 1000.0;
        // (awk writes six digits: a millionth off at most.)
        assert!((kwh(&days, 50.0) - (d.wall + estimate * 0.5)).abs() < 1e-6, "{d:?}");
        // A day all measured: the estimate does not count at all.
        let all = Day { wall_minutes: 4.0, ..d };
        assert!((kwh(&[all], 50.0) - d.wall).abs() < 1e-6);
        // A gap of an hour with the plug's counter at both ends: what it counted, the hour measured.
        let text = "0 1 m 0 0 100 300 5.0\n60 1 m 0 0 100 300 5.0\n3660 1 m 0 0 100 300 5.3\n3720 1 m 0 0 100 300 5.3\n";
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, text).unwrap();
        let out = std::process::Command::new("bash").args(["-c", ASK]).env("ORBIT_APP_HISTORY", &file).env("TZ", "UTC").output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        let g = parse_days(said.rsplit("==\n").next().unwrap())[0];
        let _ = std::fs::remove_dir_all(&dir);
        // 1 + 1 minute of watts (300 W), and the hour from the counter (0.3 kWh).
        assert!((g.wall - (0.3 + 2.0 * 300.0 * 60.0 / 3_600_000.0)).abs() < 1e-6 && (g.wall_minutes - 62.0).abs() < 1e-6 && (g.minutes - 62.0).abs() < 1e-6, "{g:?}");
        assert!((kwh(&[g], 50.0) - g.wall).abs() < 1e-6);
        // An older keeper's sums (six numbers) still read.
        assert_eq!(parse_days("20789 1 2 0.5 3 4\n")[0].wall, 0.0);
    }

    // The scripts under test run on Linux (the head, the Sparks) and use GNU tools.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_keeper_takes_the_wall_from_a_fresh_reading_else_the_meter_command() {
        let dir = std::env::temp_dir().join(format!("orbit-app-keeper-wall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let once = || {
            std::process::Command::new("bash").args(["-c", SCRIPT, "keeper", "once"]).env("ORBIT_APP_KEEP", &dir).env("PATH", "/usr/bin:/bin").status().unwrap();
            let h = std::fs::read_to_string(dir.join("history")).unwrap();
            h.lines().last().unwrap().split_whitespace().nth(6).unwrap_or("").to_string()
        };
        // No meter: "-".
        assert_eq!(once(), "-");
        // The reader's file, fresh: its last minute.
        std::fs::write(dir.join("meter.json"), r#"{"at":1,"watts":290.1,"avg":286.4,"volts":235,"source":"x"}"#).unwrap();
        assert_eq!(once(), "286.4");
        // Stale (three minutes old) with a meter command beside it: the command.
        std::process::Command::new("touch").args(["-d", "3 minutes ago"]).arg(dir.join("meter.json")).status().unwrap();
        std::fs::write(dir.join("meter-command"), "#!/bin/sh\n# meter: test\necho 301.5\n").unwrap();
        std::process::Command::new("chmod").arg("755").arg(dir.join("meter-command")).status().unwrap();
        assert_eq!(once(), "301.5");
        // A command that cannot read: "-".
        std::fs::write(dir.join("meter-command"), "#!/bin/sh\nexit 1\n").unwrap();
        assert_eq!(once(), "-");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_keeper_stops_and_starts_a_model_vade_says_needs_attention_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("orbit-app-keeper-attention-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("home/.local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        // A fake Vade: it writes down what it is asked, and answers its status from a file.
        std::fs::write(bin.join("vade"), format!("#!/bin/sh\necho \"$*\" >> {0}/calls\n[ \"$1\" = status ] && cat {0}/status\ntrue\n", dir.display())).unwrap();
        std::process::Command::new("chmod").arg("755").arg(bin.join("vade")).status().unwrap();
        std::fs::write(dir.join("wanted"), "up m --sparks 4\n").unwrap();
        let lost = r#"{"phase":"running","ready":false,"model":"m","checks":[{"name":"tunnel","ok":false}],"errors":["Vade needs attention. Run vade logs or vade doctor; use vade down before another start."]}"#;
        let loading = r#"{"phase":"loading","ready":false,"model":"m","errors":[]}"#;
        let once = |status: &str, since: &str| -> Vec<String> {
            std::fs::write(dir.join("status"), status).unwrap();
            let _ = std::fs::remove_file(dir.join("calls"));
            std::process::Command::new("bash").args(["-c", SCRIPT, "keeper", "once"]).env("ORBIT_APP_KEEP", &dir).env("HOME", dir.join("home")).env("ORBIT_APP_SINCE_BOOT", since).env("PATH", "/usr/bin:/bin").status().unwrap();
            std::fs::read_to_string(dir.join("calls")).unwrap_or_default().lines().map(str::to_string).collect()
        };
        // A model that loads: left alone.
        assert_eq!(once(loading, "60"), ["status --json"]);
        // Needs attention: the first minute only noted, the second stops it and starts it again.
        assert_eq!(once(lost, "60"), ["status --json"]);
        assert_eq!(once(lost, "60"), ["status --json", "down", "up m --sparks 4"]);
        assert_eq!(std::fs::read_to_string(dir.join("comebacks")).unwrap().lines().count(), 1);
        // Seen once, then well again: the note goes, nothing is done.
        assert_eq!(once(lost, "60"), ["status --json"]);
        assert_eq!(once(loading, "60"), ["status --json"]);
        assert_eq!(once(lost, "60"), ["status --json"]);
        // Long after the restart: left to the owner.
        assert_eq!(once(lost, "4000"), ["status --json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_minute_without_a_reading_is_not_counted_twice() {
        // 1000 written, a minute Vade was busy (written down as not ready, 0), back at 1000, then
        // 1200; a minute ready but without the counters (0); then the engine started again: 30.
        let text = "0 1 m 900 5000 50\n60 1 m 1000 6000 50\n120 0 - 0 0 50\n180 1 m 1000 6000 50\n240 1 m 1200 7000 50\n300 1 m 0 0 50\n360 1 m 1200 7000 50\n420 0 - 0 0 10\n480 1 m 30 400 50\n";
        let s = sum(&parse(text), 0);
        assert_eq!((s.written, s.read), (100.0 + 200.0 + 30.0, 1000.0 + 1000.0 + 400.0));
        assert_eq!(s.ready, 6.0);
        assert_eq!(sum(&parse(text), 450).written, 30.0);
        // The head adds up its days by the same rules.
        let dir = std::env::temp_dir().join(format!("orbit-app-history-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("history");
        std::fs::write(&file, text).unwrap();
        let out = std::process::Command::new("bash").args(["-c", ASK]).env("ORBIT_APP_HISTORY", &file).env("TZ", "UTC").output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        let days = parse_days(said.rsplit("==\n").next().unwrap());
        assert_eq!(days.len(), 1, "{said}");
        assert_eq!((days[0].written, days[0].read, days[0].ready, days[0].minutes), (s.written, s.read, s.ready, 8.0));
        assert!((days[0].kwh - s.kwh).abs() < 1e-9);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
