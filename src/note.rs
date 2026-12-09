//! A short diary of what the app noticed about the rack: a device gone or back, the head not
//! answering, the rack asked again and why, the way to the engine lost. One line each, with the
//! time, in `~/.local/state/orbit-app/events.log` (the one before in `events.log.1`). It says what
//! happened when something on the screen went away for a moment, after the fact.

use std::io::Write;
use std::path::PathBuf;

/// Kept small: a new file is begun past this size, the one before kept beside it.
const MOST: u64 = 512 * 1024;

fn file() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(state.join("orbit-app").join("events.log"))
}

/// The local time now, `2026-12-03 13:24:07`.
pub(crate) fn now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as libc::time_t).unwrap_or(0);
    // SAFETY: localtime_r writes only into the struct it is given.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
        return secs.to_string();
    }
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Writes one line down. Never in the way: a line that cannot be written is left out.
pub fn note(what: &str) {
    let Some(path) = file() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MOST) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let line: String = what.chars().filter(|c| *c != '\n').take(400).collect();
        let _ = writeln!(f, "{} {line}", now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_reads_as_a_date() {
        let t = now();
        assert_eq!(t.len(), 19, "{t}");
        assert_eq!((&t[4..5], &t[10..11], &t[13..14]), ("-", " ", ":"));
    }
}
