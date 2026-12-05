//! Opening a terminal for the terminal programs: Vade's own chat runs on the head (where Vade
//! is), over SSH with the app's key from another computer. The coding agents run on this computer,
//! in your home folder, with `orbit code` (see `code`): Orbit's own settings for each of them,
//! through Orbit's door, remote access or a tunnel, as from any terminal.

use crate::prep;
use crate::rack::Device;
use std::process::{Command, Stdio};

/// What opens in a terminal: Vade's chat on the head, then the coding agents `orbit code` starts here.
pub const PROGRAMS: [(&str, &str); 6] = [("Vade chat", "chat"), ("Codex", "connect codex"), ("Claude Code", "connect claude"), ("OpenCode", "connect opencode"), ("Hermes", "connect hermes"), ("Pi", "connect pi")];

/// What runs on the head for Vade's own chat, in a login shell (that is where `vade` is on the path).
fn script(words: &str) -> String {
    format!("vade {words}")
}

fn line(words: &str) -> String {
    format!("bash -lc {}", quoted(&script(words)))
}

/// The pause after it, on this computer: also a connection that failed leaves its message readable.
const PAUSE: &str = "echo; read -n 1 -s -r -p \"Press a key to close.\"";

fn quoted(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', r"'\''"))
}

/// The program and its arguments, without the terminal in front.
pub fn argv(head: &Device, words: &str) -> Vec<String> {
    if head.this {
        return vec!["bash".into(), "-c".into(), format!("{}; {PAUSE}", line(words))];
    }
    let mut cmd = prep::ssh_with(&head.address, &head.user, &["-t"]);
    cmd.arg(line(words));
    let ssh: Vec<String> = std::iter::once(cmd.get_program().to_string_lossy().into_owned()).chain(cmd.get_args().map(|a| a.to_string_lossy().into_owned())).map(|a| quoted(&a)).collect();
    vec!["bash".into(), "-c".into(), format!("{}; {PAUSE}", ssh.join(" "))]
}

/// A terminal on a device, over the way the app has into it: this computer's own access, or
/// the app's key. On this computer it is just a terminal.
pub fn shell(d: &Device) -> Result<(), String> {
    if d.this {
        return spawn(&[]);
    }
    let ssh: Vec<String> = if !d.own.is_empty() {
        vec!["ssh".into(), "-t".into(), d.own.clone()]
    } else if !d.user.is_empty() {
        let cmd = prep::ssh_with(&d.address, &d.user, &["-t"]);
        std::iter::once(cmd.get_program().to_string_lossy().into_owned()).chain(cmd.get_args().map(|a| a.to_string_lossy().into_owned())).collect()
    } else {
        return Err("The app has no way into this device yet.".into());
    };
    let line: Vec<String> = ssh.iter().map(|a| quoted(a)).collect();
    spawn(&["bash".into(), "-c".into(), format!("{}; {PAUSE}", line.join(" "))])
}

/// A script of the app's own in a terminal on this computer, which stays open at its end.
pub fn local(script: &str) -> Result<(), String> {
    spawn(&["bash".into(), "-c".into(), format!("{script}; {PAUSE}")])
}

/// Opens it in the desktop's own terminal. `words` must be one of `PROGRAMS`' commands.
pub fn open(head: &Device, words: &str) -> Result<(), String> {
    if !PROGRAMS.iter().any(|(_, w)| *w == words) {
        return Err("Not one of Vade's programs.".into());
    }
    if let Some(client) = words.strip_prefix("connect ") {
        // This very program, so the terminal starts the same Orbit (also where `orbit` is not on the path).
        let me = crate::updates::exe();
        return spawn(&["bash".into(), "-lc".into(), format!("cd ~ && {} code {client}; {PAUSE}", quoted(&me))]);
    }
    spawn(&argv(head, words))
}

/// The line a terminal runs for `orbit code`: in your home folder, this very program, the agent,
/// and what goes to it.
fn agent_line(me: &str, agent: &str, more: &[String]) -> String {
    let words: Vec<String> = std::iter::once(agent.to_string()).chain(more.iter().cloned()).map(|w| quoted(&w)).collect();
    format!("cd ~ && {} code {}; {PAUSE}", quoted(me), words.join(" "))
}

/// The bar's >_ and make icons (`orbit-app --agent [theme|plugin|app|game]`): Omarchy's default
/// agent, when Orbit can start it, on the rack's model, in a terminal in your home folder; with a
/// kind, asked to make one in Omarchy's own words, as the Agents panel's make icons ask.
pub fn agent_cmd(kind: &str) -> i32 {
    let agent = crate::code::default_agent();
    let more = match kind {
        "" => Vec::new(),
        k => match crate::code::make_prompt(k) {
            Some(p) => crate::code::prompt_args(agent, p),
            None => {
                eprintln!("Orbit makes a theme, a plugin, an app or a game.");
                return 2;
            }
        },
    };
    match spawn(&["bash".into(), "-lc".into(), agent_line(&crate::updates::exe(), agent, &more)]) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn spawn(run: &[String]) -> Result<(), String> {
    // The desktop's chosen terminal first, then the common ones by name.
    for (term, flag) in [("xdg-terminal-exec", None), ("foot", None), ("alacritty", Some("-e")), ("kitty", None), ("ghostty", Some("-e")), ("gnome-terminal", Some("--")), ("konsole", Some("-e")), ("xterm", Some("-e"))] {
        let mut cmd = Command::new(term);
        cmd.args(flag.filter(|_| !run.is_empty())).args(run).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if cmd.spawn().is_ok() {
            return Ok(());
        }
    }
    Err("No terminal was found to open it in.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_terminal_gets_vades_command_here_or_over_ssh() {
        let mut head = Device { name: "h".into(), address: "10.0.0.9".into(), mac: String::new(), kind: "spark".into(), this: true, user: "u".into(), ssh: String::new(), models: String::new(), own: String::new(), drawing: String::new() };
        assert_eq!(argv(&head, "chat")[..2], ["bash".to_string(), "-c".to_string()]);
        assert!(argv(&head, "chat")[2].starts_with("bash -lc 'vade chat'; echo; read"));
        // A coding agent: Vade is told where the real program is.
        head.this = false;
        let far = argv(&head, "connect pi");
        assert!(far[2].starts_with("'ssh' ") && far[2].contains("'-t' 'u@10.0.0.9' "));
        // Every line the terminal gets is a valid shell line, here and over ssh.
        for words in PROGRAMS.iter().map(|(_, w)| *w) {
            for h in [true, false] {
                head.this = h;
                assert!(std::process::Command::new("bash").args(["-n", "-c", &argv(&head, words)[2]]).status().unwrap().success());
                assert!(std::process::Command::new("bash").args(["-n", "-c", &script(words)]).status().unwrap().success());
            }
        }
        assert!(open(&head, "chat; rm -rf x").is_err());
        // The bar's make icons: the prompt reaches the agent whole, quotes and all.
        let p = crate::code::make_prompt("game").unwrap();
        let line = agent_line("/home/u/.local/bin/orbit-app", "claude", &crate::code::prompt_args("claude", p));
        assert!(line.starts_with("cd ~ && '/home/u/.local/bin/orbit-app' code 'claude' '--' 'Make me a new game"));
        let out = std::process::Command::new("bash").args(["-c", &format!("printf '%s\\n' {}", line.split(" code ").nth(1).unwrap().split("; echo").next().unwrap())]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).lines().nth(2), Some(p));
    }
}
