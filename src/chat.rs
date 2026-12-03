//! Talking to the model that runs, over Vade's own address (the OpenAI chat API it serves).
//! Vade's engine listens on the head only. When the head is another computer, the app reaches
//! it the way Vade's guide says: an SSH tunnel to that address, opened with the app's own key.

use crate::prep;
use crate::rack::Device;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    /// `user` or `assistant`.
    pub role: String,
    pub text: String,
    /// What the model thought before it answered, where it says so.
    pub thinking: String,
}

#[derive(Clone, Debug, Default)]
pub struct Talk {
    pub turns: Vec<Turn>,
    pub busy: bool,
    pub error: Option<String>,
    /// The last answer: tokens written, and how fast.
    pub tokens: u64,
    pub per_second: f32,
    /// Counts the answers asked for and stopped: an answer that was stopped writes nothing more.
    pub turn: u64,
}

/// Stops the answer being written, at once, also while the engine is silent: what arrives
/// later is dropped. An exchange that got no word is taken back.
pub fn stop(shared: &Shared) {
    let mut t = shared.lock().unwrap();
    if t.busy {
        t.busy = false;
        t.turn += 1;
        tidy(&mut t);
    }
}

/// A question that got no answer at all is taken out again, so that the next request does
/// not carry an empty answer or two questions in a row.
fn tidy(t: &mut Talk) {
    if t.turns.last().is_some_and(|x| x.role == "assistant" && x.text.is_empty() && x.thinking.is_empty()) {
        t.turns.pop();
        if t.turns.last().is_some_and(|x| x.role == "user") {
            t.turns.pop();
        }
    }
}

pub type Shared = Arc<Mutex<Talk>>;

/// The address of the engine as this computer reaches it, and the tunnel that carries it
/// when the head is another computer (closed when this is dropped).
pub struct Line {
    pub url: String,
    tunnel: Option<Child>,
}

impl Drop for Line {
    fn drop(&mut self) {
        if let Some(child) = &mut self.tunnel {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The port in an address like `http://localhost:18080/v1`.
fn port_of(endpoint: &str) -> u16 {
    endpoint.rsplit(':').next().and_then(|rest| rest.split('/').next()).and_then(|p| p.parse().ok()).unwrap_or(18080)
}

/// Opens the way to the engine: direct when the head is this computer, else a tunnel.
/// `ORBIT_APP_ENDPOINT` names another address (a stand-in, for trying the chat with no rack).
pub fn line(head: &Device, endpoint: &str) -> Result<Line, String> {
    if let Ok(url) = std::env::var("ORBIT_APP_ENDPOINT") {
        return Ok(Line { url: url.trim_end_matches('/').to_string(), tunnel: None });
    }
    let port = port_of(endpoint);
    if head.this {
        return Ok(Line { url: format!("http://127.0.0.1:{port}/v1"), tunnel: None });
    }
    // A free port here, then the tunnel to the engine's port on the head.
    let here = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
    let mut cmd = prep::ssh_with(&head.address, &head.user, &["-N", "-o", "ExitOnForwardFailure=yes", "-L", &format!("127.0.0.1:{here}:127.0.0.1:{port}")]);
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("The tunnel to the head did not open: {e}"))?;
    for _ in 0..40 {
        if std::net::TcpStream::connect(("127.0.0.1", here)).is_ok() {
            return Ok(Line { url: format!("http://127.0.0.1:{here}/v1"), tunnel: Some(child) });
        }
        // An ssh that ended has failed: say why, and let a refusal start the quiet time.
        if let Ok(Some(_)) = child.try_wait() {
            let mut why = String::new();
            if let Some(mut e) = child.stderr.take() {
                use std::io::Read;
                let _ = e.read_to_string(&mut why);
            }
            if why.contains("Connection refused") {
                prep::refused(&head.address);
            }
            let why = why.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
            return Err(if why.is_empty() { "The tunnel to the head did not open.".into() } else { format!("The tunnel to the head did not open: {why}") });
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("The tunnel to the head did not open.".into())
}

/// The first model the address lists (Vade serves one).
pub fn model(url: &str) -> Option<String> {
    let v: serde_json::Value = ureq::get(&format!("{url}/models")).timeout(Duration::from_secs(5)).call().ok()?.into_json().ok()?;
    v["data"][0]["id"].as_str().map(str::to_string)
}

/// What one line of the answer's stream adds: thinking, text, and the tokens written when it says.
fn piece(line: &str) -> Option<(String, String, Option<u64>)> {
    let data = line.strip_prefix("data:")?.trim();
    let v: serde_json::Value = serde_json::from_str(data).ok()?;
    let delta = &v["choices"][0]["delta"];
    let word = |k: &str| delta[k].as_str().unwrap_or("").to_string();
    Some((word("reasoning_content"), word("content"), v["usage"]["completion_tokens"].as_u64()))
}

/// Sends what was typed and fills the answer in as it arrives. `stop` ends it early.
pub fn send(shared: &Shared, url: String, model: Option<String>, said: String, stop: Arc<AtomicBool>) {
    let (messages, turn): (Vec<serde_json::Value>, u64) = {
        let mut t = shared.lock().unwrap();
        t.turns.push(Turn { role: "user".into(), text: said, thinking: String::new() });
        let all = t.turns.iter().map(|x| serde_json::json!({ "role": x.role, "content": x.text })).collect();
        t.turns.push(Turn { role: "assistant".into(), ..Turn::default() });
        (t.busy, t.error, t.tokens, t.per_second) = (true, None, 0, 0.0);
        t.turn += 1;
        (all, t.turn)
    };
    let shared = shared.clone();
    stop.store(false, Ordering::Relaxed);
    std::thread::spawn(move || {
        // Vade serves one model; when its name is not known here, the address is asked for it.
        let model = model.or_else(|| self::model(&url)).unwrap_or_default();
        let body = serde_json::json!({ "model": model, "messages": messages, "stream": true, "stream_options": { "include_usage": true } });
        let began = Instant::now();
        let mut first: Option<Instant> = None;
        let result = (|| -> Result<(), String> {
            let resp = ureq::post(&format!("{url}/chat/completions")).timeout(Duration::from_secs(3600)).set("Content-Type", "application/json").send_string(&body.to_string()).map_err(|e| match e {
                ureq::Error::Status(code, r) => format!("The engine answered {code}: {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>()),
                other => format!("The engine did not answer: {other}"),
            })?;
            for line in BufReader::new(resp.into_reader()).lines() {
                let line = line.map_err(|e| format!("The answer broke off: {e}"))?;
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if line.trim() == "data: [DONE]" {
                    break;
                }
                let Some((thinking, text, tokens)) = piece(&line) else { continue };
                if first.is_none() && !(thinking.is_empty() && text.is_empty()) {
                    first = Some(Instant::now());
                }
                let mut t = shared.lock().unwrap();
                if t.turn != turn {
                    return Ok(());
                }
                if let Some(n) = tokens {
                    t.tokens = n;
                    let secs = first.unwrap_or(began).elapsed().as_secs_f32();
                    t.per_second = if secs > 0.05 { n as f32 / secs } else { 0.0 };
                }
                if let Some(answer) = t.turns.last_mut() {
                    answer.thinking.push_str(&thinking);
                    answer.text.push_str(&text);
                }
            }
            Ok(())
        })();
        let mut t = shared.lock().unwrap();
        if t.turn != turn {
            return;
        }
        t.busy = false;
        if let Err(e) = result {
            crate::note::note(&format!("an answer in the chat failed: {e}"));
            t.error = Some(e);
        }
        tidy(&mut t);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stream_is_read_piece_by_piece() {
        assert_eq!(piece(r#"data: {"choices":[{"delta":{"content":"Hi"}}]}"#), Some((String::new(), "Hi".to_string(), None)));
        assert_eq!(piece(r#"data: {"choices":[{"delta":{"reasoning_content":"hm"}}]}"#), Some(("hm".to_string(), String::new(), None)));
        assert_eq!(piece(r#"data: {"choices":[],"usage":{"completion_tokens":42}}"#), Some((String::new(), String::new(), Some(42))));
        assert_eq!(piece(": keep-alive"), None);
        assert_eq!(port_of("http://localhost:18080/v1"), 18080);
        assert_eq!(port_of(""), 18080);
    }
}
