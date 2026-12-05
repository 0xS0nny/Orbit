//! `orbit-app code`: a coding agent in the folder you are in, on this computer, talking to the
//! model the rack runs. Orbit opens the way to the engine (a tunnel when the head is another
//! computer), writes the agent's settings into a folder of its own (your own settings are not
//! touched), and starts the agent there. When the agent ends, the way closes.
//!
//!   cd ~/my-project && orbit code               OpenCode
//!   orbit code pi | codex | claude | hermes      the others
//!   orbit code claude -p "…"                     anything after the agent's name goes to it
//!
//! The way: Orbit's door on the head when this computer is the head, the rack's remote access,
//! the way `orbit connect` kept, or a tunnel to the head. The agent works with its usual rights in
//! this folder: it asks before it changes things, as it is set up to. Its settings name the
//! provider "Orbit"; your own settings and logins of these programs are not used or touched.

use crate::{chat, rack};
use std::process::Command;
use std::time::Duration;

/// The agents Orbit can start here.
pub const AGENTS: [&str; 5] = ["opencode", "pi", "codex", "claude", "hermes"];

/// What the engine says about itself: the served model and its limits. `key`: the gateway's.
fn capabilities(url: &str, key: &str) -> (Option<String>, u64, u64) {
    let get = |path: &str| -> serde_json::Value { ureq::get(&format!("{url}/{path}")).set("Authorization", &format!("Bearer {key}")).timeout(Duration::from_secs(5)).call().ok().and_then(|r| r.into_json().ok()).unwrap_or_default() };
    let v = get("capabilities");
    let model = v["model"].as_str().map(str::to_string).or_else(|| get("models")["data"][0]["id"].as_str().map(str::to_string)).or_else(|| chat::model(url));
    (model, v["context_limit"].as_u64().unwrap_or(131072), v["output_limit"].as_u64().unwrap_or(16384))
}

fn opencode_config(url: &str, key: &str, model: &str, context: u64, output: u64) -> String {
    serde_json::json!({
        "$schema": "https://opencode.ai/config.json",
        "model": format!("orbit/{model}"),
        "autoupdate": false,
        "share": "disabled",
        "provider": { "orbit": {
            "npm": "@ai-sdk/openai-compatible",
            "name": "Orbit",
            "options": { "baseURL": url, "apiKey": key },
            "models": { model: { "name": model, "limit": { "context": context, "output": output }, "attachment": true, "modalities": { "input": ["text", "image"], "output": ["text"] } } }
        }}
    })
    .to_string()
}

fn pi_models(url: &str, key: &str, model: &str, context: u64, output: u64) -> String {
    // The same form Vade writes for Pi (`vade connect pi`).
    serde_json::json!({ "providers": { "orbit": {
        "baseUrl": url, "api": "openai-completions", "apiKey": key,
        "compat": { "supportsDeveloperRole": false, "supportsReasoningEffort": false, "maxTokensField": "max_tokens" },
        "models": [ { "id": model, "contextWindow": context, "maxTokens": output, "input": ["text", "image"] } ]
    }}})
    .to_string()
}

/// Codex: its own home with a provider for the engine (Responses API, as Vade's own setup for it).
fn codex_config(url: &str, model: &str, context: u64, catalog: &std::path::Path) -> String {
    format!(
        "model = \"{model}\"\nmodel_provider = \"orbit\"\nmodel_catalog_json = \"{}\"\nmodel_context_window = {context}\nmodel_auto_compact_token_limit = {}\nweb_search = \"disabled\"\ncheck_for_update_on_startup = false\n\n[model_providers.orbit]\nname = \"Orbit\"\nbase_url = \"{url}\"\nwire_api = \"responses\"\nenv_key = \"ORBIT_API_KEY\"\nrequires_openai_auth = false\nsupports_websockets = false\n\n[analytics]\nenabled = false\n",
        catalog.display(),
        context * 6 / 10
    )
}

fn codex_catalog(model: &str, context: u64, output: u64) -> String {
    serde_json::json!({ "models": [{
        "slug": model, "display_name": model, "description": "The model the rack runs, through Orbit",
        "default_reasoning_level": null, "supported_reasoning_levels": [], "shell_type": "shell_command", "visibility": "list",
        "supported_in_api": true, "priority": 1, "upgrade": null,
        "base_instructions": "You are a coding assistant. Complete the user's request using the provided tools when needed. Follow workspace instructions and tool permissions.",
        "supports_reasoning_summaries": false, "default_reasoning_summary": "none", "support_verbosity": false, "default_verbosity": null,
        "apply_patch_tool_type": "freeform", "web_search_tool_type": "text", "truncation_policy": { "mode": "tokens", "limit": output },
        "supports_parallel_tool_calls": false, "supports_image_detail_original": false, "context_window": context, "max_context_window": context,
        "auto_compact_token_limit": context * 6 / 10, "experimental_supported_tools": [], "input_modalities": ["text", "image"],
        "supports_search_tool": false, "supports_experimental_context": false, "use_responses_lite": false
    }]})
    .to_string()
}

/// Hermes: its own home with the engine as a custom provider.
fn hermes_config(url: &str, key: &str, model: &str, context: u64) -> String {
    format!("model:\n  default: \"{model}\"\n  provider: custom\n  base_url: \"{url}\"\n  api_key: \"{key}\"\n  api_mode: chat_completions\n  context_length: {context}\n  streaming: true\nfallback_providers: []\nupdates:\n  check: false\ndisplay:\n  streaming: true\n")
}

/// Whether a program is on this computer's path.
/// The skills you (or Omarchy) keep in an agent's own folder: the agent started here has a folder
/// of Orbit's, so they are linked into it and read where they are (`omarchy-make-theme`, say).
fn link_skills(own: &str, into: &std::path::Path) {
    if let Some(home) = std::env::var_os("HOME") {
        link_skills_from(std::path::Path::new(&home), own, into);
    }
}

fn link_skills_from(home: &std::path::Path, own: &str, into: &std::path::Path) {
    let from = home.join(own);
    let to = into.join("skills");
    if from.is_dir() && std::fs::symlink_metadata(&to).is_err() {
        let _ = std::os::unix::fs::symlink(&from, &to);
    }
}

/// What the agent is asked to make, in Omarchy's own words (`omarchy-agent-make`), so Orbit's
/// make icons in the bar do what the Agents panel's do, with the rack's model.
pub fn make_prompt(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "theme" => "Make me a new Omarchy theme. Ask me what look or inspiration I have in mind, then build it following the omarchy-make-theme skill and switch to it.",
        "plugin" => "Make me a new Omarchy shell plugin. Ask me what I'd like it to do, then build it following the omarchy-make-plugin skill and enable it.",
        "app" => "Make me a new app for my Omarchy desktop. Ask me what it should do, then build it following the omarchy-make-app skill and install it so it shows up in the app launcher.",
        "game" => "Make me a new game for my Omarchy desktop. Ask me what kind of game I'd like, or which game in Game Vibes to keep working on, then build it following the omarchy-make-game skill and open it in Game Vibes.",
        _ => return None,
    })
}

/// A first message for the agent, the way each one takes it and stays open for the answer.
pub fn prompt_args(agent: &str, prompt: &str) -> Vec<String> {
    match agent {
        "opencode" => vec!["--prompt".into(), prompt.into()],
        "claude" | "codex" => vec!["--".into(), prompt.into()],
        "hermes" => vec!["chat".into(), "--tui".into(), format!("--query={prompt}")],
        _ => vec![prompt.into()],
    }
}

/// The agent the bar opens: Omarchy's default agent when Orbit can start it, else OpenCode.
pub fn default_agent() -> &'static str {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let chosen = std::fs::read_to_string(home.join(".config/omarchy/defaults/agent")).unwrap_or_default();
    AGENTS.iter().copied().find(|a| *a == chosen.trim()).unwrap_or("opencode")
}

fn installed(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| {
        let f = d.join(program);
        f.is_file() && std::fs::metadata(&f).is_ok_and(|m| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0)
    }))
}

/// Runs the agent in the current folder; returns its exit code. `more` goes to the agent.
pub fn run(agent: &str, more: &[String]) -> i32 {
    let agent = if agent.is_empty() { "opencode" } else { agent };
    if !AGENTS.contains(&agent) {
        eprintln!("Orbit starts these agents here: {}.", AGENTS.join(", "));
        return 2;
    }
    // The way to the model: the rack's remote access when it answers (no tunnel, nothing of this
    // computer's own setup needed), else the way `orbit connect` kept, else a tunnel to the head.
    let rack = rack::load();
    // Not installed on this computer: on the rack's head, where Orbit and the agents are, in this
    // same terminal (its files are then the head's).
    if !installed(agent) {
        if let Some(head) = rack.as_ref().and_then(|r| r.device.iter().find(|d| d.address == r.head && !d.this).cloned()) {
            let name = if head.name.is_empty() { head.address.clone() } else { head.name.clone() };
            eprintln!("{agent} is not installed on this computer: it runs on {name} instead, in this terminal (its folder is your home there).");
            let mut ssh = crate::prep::ssh_with(&head.address, &head.user, &["-t"]);
            let words: Vec<String> = more.iter().map(|w| format!("'{}'", w.replace('\'', "'\\''"))).collect();
            ssh.arg(format!("bash -lc 'cd ~ && o=\"$HOME/.local/bin/orbit-app\"; [ -x \"$o\" ] || o=orbit-app; \"$o\" code {agent} {}'", words.join(" ").replace('\'', "'\\''")));
            return match ssh.status() {
                Ok(s) => s.code().unwrap_or(0),
                Err(e) => {
                    eprintln!("{name} could not be reached ({e}).");
                    1
                }
            };
        }
        eprintln!("{agent} is not installed on this computer. Install it, or run `orbit code {agent}` on the rack's head.");
        return 1;
    }
    // On the rack's head itself nothing has to be set up: Orbit's door there (it counts the
    // tokens live), else Vade's own address.
    let here = || {
        [format!("http://127.0.0.1:{}/v1", crate::remote::PORT), "http://127.0.0.1:18080/v1".to_string()]
            .into_iter()
            .find(|url| crate::remote::check(url, "local").is_ok_and(|m| !m.contains("no model")))
            .map(|url| (url, "local".to_string()))
    };
    let gateway = rack.as_ref().filter(|r| !r.remote.is_off()).map(|r| (r.remote.url.clone(), r.remote.key.clone())).or_else(|| crate::remote::saved().map(|s| (s.url, s.key))).or_else(|| if rack.is_none() { here() } else { None });
    let mut tunnel = None;
    let (url, key, through) = match gateway.filter(|(url, key)| crate::remote::check(url, key).is_ok()) {
        Some((url, key)) => (url.clone(), key, if url.starts_with("http://127.0.0.1") { format!("this computer ({url})") } else { format!("remote access at {url}") }),
        None => {
            let Some(rack) = rack else {
                eprintln!("Orbit is not set up on this computer: open the app once and let it find the rack, or keep a way to another rack's remote access with `orbit connect URL KEY`.");
                return 1;
            };
            let Some(head) = rack.device.iter().find(|d| d.address == rack.head).cloned() else {
                eprintln!("No device runs the rack.");
                return 1;
            };
            let status = crate::engine::on_head(&head, &format!("{}; printf '%s' \"$S\" | tr -d '\\n'; echo; curl -s -m 1 http://127.0.0.1:{}/orbit/live >/dev/null && echo door", crate::run::ASK_STATUS, crate::remote::PORT));
            let said = crate::prep::output(&mut { status }, None).unwrap_or_default();
            let v: serde_json::Value = serde_json::from_str(said.lines().next().unwrap_or("").trim()).unwrap_or_default();
            // Through Orbit's door on the head when it is there: the tokens are counted live.
            let door = said.lines().any(|l| l.trim() == "door");
            if v["ready"].as_bool() != Some(true) {
                eprintln!("No model is running. Start one in Orbit (Models), then try again.");
                return 1;
            }
            let endpoint = if door { format!("http://127.0.0.1:{}/v1", crate::remote::PORT) } else { v["endpoint"].as_str().unwrap_or("").to_string() };
            let line = match chat::line(&head, &endpoint) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("{e}");
                    return 1;
                }
            };
            let url = line.url.clone();
            tunnel = Some(line);
            (url, "no-key-required".to_string(), format!("a tunnel to {}", head.name))
        }
    };
    let (Some(model), context, output) = capabilities(&url, &key) else {
        eprintln!("No model is running there right now (or it did not say which). Start one in Orbit (Models), then try again.");
        return 1;
    };
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join(format!("orbit-app-code-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&base);
    eprintln!("{agent} on {model}, through {through}. Your folder: {}", std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default());
    let mut cmd = match agent {
        "opencode" => {
            let file = base.join("opencode.json");
            let _ = std::fs::write(&file, opencode_config(&url, &key, &model, context, output));
            let mut c = Command::new("opencode");
            // Its own server: OpenCode's shared background server keeps the settings it started with.
            c.env("OPENCODE_CONFIG", &file).env("OPENCODE_DISABLE_CLAUDE_CODE_PROMPT", "1").arg("--standalone");
            c
        }
        "codex" => {
            let catalog = base.join("models.json");
            let _ = std::fs::write(&catalog, codex_catalog(&model, context, output));
            let _ = std::fs::write(base.join("config.toml"), codex_config(&url, &model, context, &catalog));
            link_skills(".codex/skills", &base);
            let mut c = Command::new("codex");
            c.env("CODEX_HOME", &base).env("ORBIT_API_KEY", &key);
            c
        }
        "claude" => {
            // Its own settings folder: your Claude login is never used for this (or touched).
            let _ = std::fs::write(base.join(".claude.json"), r#"{"hasCompletedOnboarding":true}"#);
            link_skills(".claude/skills", &base);
            let models = [("ANTHROPIC_MODEL", &model), ("ANTHROPIC_DEFAULT_OPUS_MODEL", &model), ("ANTHROPIC_DEFAULT_SONNET_MODEL", &model), ("ANTHROPIC_DEFAULT_HAIKU_MODEL", &model), ("CLAUDE_CODE_SUBAGENT_MODEL", &model)];
            let mut c = Command::new("claude");
            c.env("CLAUDE_CONFIG_DIR", &base).env("ANTHROPIC_BASE_URL", url.trim_end_matches("/v1")).env("ANTHROPIC_AUTH_TOKEN", &key).env_remove("ANTHROPIC_API_KEY");
            for (k, v) in models {
                c.env(k, v);
            }
            c.env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1").env("CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS", "1").env("ENABLE_TOOL_SEARCH", "false").env("CLAUDE_CODE_ATTRIBUTION_HEADER", "0");
            c.env("CLAUDE_CODE_MAX_CONTEXT_TOKENS", context.to_string()).env("CLAUDE_CODE_MAX_OUTPUT_TOKENS", output.to_string());
            c
        }
        "hermes" => {
            let _ = std::fs::write(base.join("config.yaml"), hermes_config(&url, &key, &model, context));
            link_skills(".hermes/skills", &base);
            let mut c = Command::new("hermes");
            c.env("HERMES_HOME", &base);
            c
        }
        _ => {
            let dir = base.join("pi");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("models.json"), pi_models(&url, &key, &model, context, output));
            link_skills(".pi/agent/skills", &dir);
            let mut c = Command::new("pi");
            c.env("PI_CODING_AGENT_DIR", &dir).env("PI_TELEMETRY", "0").args(["--provider", "orbit", "--model", &model]);
            c
        }
    };
    cmd.args(more);
    let code = match cmd.status() {
        Ok(s) => s.code().unwrap_or(0),
        Err(e) => {
            eprintln!("{agent} could not be started here ({e}). Is it installed on this computer?");
            1
        }
    };
    let _ = std::fs::remove_dir_all(&base);
    drop(tunnel);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_makes_with_omarchys_words_the_way_each_agent_takes_them() {
        for kind in ["theme", "plugin", "app", "game"] {
            assert!(make_prompt(kind).unwrap().contains(&format!("omarchy-make-{kind} skill")));
        }
        assert!(make_prompt("x").is_none());
        assert_eq!(prompt_args("opencode", "p"), ["--prompt", "p"]);
        assert_eq!(prompt_args("claude", "-p"), ["--", "-p"]);
        assert_eq!(prompt_args("pi", "p"), ["p"]);
        assert_eq!(prompt_args("hermes", "p")[2], "--query=p");
        // Skills are linked in once, where they are; none where there are none.
        let dir = std::env::temp_dir().join(format!("orbit-app-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home/.claude/skills/omarchy-make-theme")).unwrap();
        std::fs::create_dir_all(dir.join("own")).unwrap();
        let home = dir.join("home");
        link_skills_from(&home, ".claude/skills", &dir.join("own"));
        link_skills_from(&home, ".claude/skills", &dir.join("own"));
        link_skills_from(&home, ".pi/agent/skills", &dir.join("none"));
        assert!(dir.join("own/skills/omarchy-make-theme").is_dir() && !dir.join("none/skills").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_settings_name_the_engine_and_the_model() {
        let o: serde_json::Value = serde_json::from_str(&opencode_config("http://127.0.0.1:4/v1", "k", "m", 10, 2)).unwrap();
        assert_eq!(o["model"], "orbit/m");
        assert_eq!(o["provider"]["orbit"]["options"]["baseURL"], "http://127.0.0.1:4/v1");
        assert_eq!(o["provider"]["orbit"]["models"]["m"]["limit"]["context"], 10);
        let p: serde_json::Value = serde_json::from_str(&pi_models("u", "k", "m", 10, 2)).unwrap();
        assert_eq!(p["providers"]["orbit"]["models"][0]["id"], "m");
        let c = codex_config("http://h/v1", "m", 100, std::path::Path::new("/x/models.json"));
        assert!(c.contains("base_url = \"http://h/v1\"") && c.contains("env_key = \"ORBIT_API_KEY\"") && !c.to_lowercase().contains("vade"));
        let _: serde_json::Value = serde_json::from_str(&codex_catalog("m", 100, 10)).unwrap();
        assert!(hermes_config("u", "k", "m", 5).contains("base_url: \"u\""));
    }
}
