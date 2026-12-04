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
}

/// What a stretch of days costs: the graphics cards' energy, plus the owner's estimate for the
/// rest for as long as the keeper was writing.
pub fn kwh(days: &[Day], other_watts: f32) -> f64 {
    days.iter().map(|d| d.kwh + other_watts as f64 * d.minutes / 60.0 / 1000.0).sum()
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
            Some(Line { at: w.first()?.parse().ok()?, ready: *w.get(1)? == "1", out: w.get(3)?.parse().ok()?, read: w.get(4)?.parse().ok()?, watts: w.get(5)?.parse().ok()? })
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
const ASK: &str = r#"H=${ORBIT_APP_HISTORY:-$HOME/.orbit-app/history}
systemctl --user is-active orbit-app-keeper.service 2>/dev/null | sed "s/^/active=/"
test -f ~/.orbit-app/comeback && echo comeback=1
echo "wanted=$(cat ~/.orbit-app/wanted 2>/dev/null)"
OFF=$(date +%z | awk '{ s = (substr($0, 1, 1) == "-") ? -1 : 1; print s * (substr($0, 2, 2) * 3600 + substr($0, 4, 2) * 60) }')
echo "zone=$OFF"
echo ==
tail -n 2900 "$H" 2>/dev/null
echo ==
awk -v off="$OFF" 'NR == 1 { po = ($2 == 1 && $4 > 0) ? $4 + 0 : 0; pi = ($2 == 1 && $5 > 0) ? $5 + 0 : 0 } NR > 1 && $1 >= pa { d = int(($1 + off) / 86400); if ($2 == 1 && $4 > 0) { w[d] += ($4 >= po ? $4 - po : $4); po = $4 + 0 } if ($2 == 1 && $5 > 0) { r[d] += ($5 >= pi ? $5 - pi : $5); pi = $5 + 0 } dt = $1 - pa; if (dt > 120) dt = 120; k[d] += $6 * dt / 3600000; m[d] += dt / 60; if ($2 == 1) y[d] += dt / 60 } { pa = $1 } END { for (d in m) print d, w[d] + 0, r[d] + 0, k[d] + 0, y[d] + 0, m[d] }' "$H" 2>/dev/null | sort -n | tail -n 400
true"#;

fn parse_days(text: &str) -> Vec<Day> {
    text.lines()
        .filter_map(|l| {
            let w: Vec<f64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (w.len() == 6).then(|| Day { day: w[0] as i64, written: w[1], read: w[2], kwh: w[3], ready: w[4], minutes: w[5] })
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
    let said = output(&mut on_head(head, ASK), None).unwrap_or_default();
    let mut parts = said.splitn(3, "==\n");
    let (top, history, days) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let mut k = shared.lock().unwrap();
    k.installed = top.lines().any(|l| l.trim() == "active=active");
    k.comeback = top.contains("comeback=1");
    k.wanted = top.lines().find_map(|l| l.strip_prefix("wanted=")).unwrap_or("").trim().to_string();
    k.zone = top.lines().find_map(|l| l.strip_prefix("zone=")).and_then(|z| z.trim().parse().ok()).unwrap_or(0);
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

fn job(shared: &Shared, head: &Device, what: &str, work: impl FnOnce() -> Result<String, String> + Send + 'static) {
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
