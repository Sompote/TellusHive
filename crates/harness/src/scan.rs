//! Finds the model providers and coding agents already on this computer and connects them,
//! the way opencode does on first start: a catalogue of known providers, each with the key
//! variables it is read from (models.dev's `env` lists), keys saved by opencode
//! (`auth.json`), model servers running on this machine, and the coding-agent programs.
//!
//! Every key found is checked against the provider's model list before it is used, so a stale
//! key in the shell profile is reported, not connected. Keys are not copied from the
//! environment into the settings file: the provider keeps the variable's name and reads it
//! when it calls. A key that only opencode saved is copied (the settings file is owner-only).
//!
//! Works on macOS, Linux and Windows. A window started from the Finder or the Dock does not
//! inherit what the shell profile exports, so on macOS and Linux the login shell is asked
//! for its environment; on Windows the user and machine variables are read from the registry,
//! which also holds variables set (with `setx` or the System dialog) after Explorer started.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use th_llm::Provider;

use crate::config::Settings;
use crate::external::find_program;

/// A cloud provider with an OpenAI-compatible API.
pub struct Known {
    pub name: &'static str,
    pub label: &'static str,
    pub base_url: &'static str,
    /// Key variables, in the order they are tried (models.dev / opencode names).
    pub env: &'static [&'static str],
    /// The provider id opencode saves its key under in auth.json.
    pub opencode_id: &'static str,
    /// Preferred default models, the first one the provider lists wins.
    pub models: &'static [&'static str],
    pub vision: bool,
}

/// Ordered by preference for the default model: OpenRouter reaches every model with one key.
pub const KNOWN: &[Known] = &[
    Known { name: "openrouter", label: "OpenRouter", base_url: "https://openrouter.ai/api/v1", env: &["OPENROUTER_API_KEY"], opencode_id: "openrouter", models: &["deepseek/deepseek-v4.1-flash-1017", "deepseek/deepseek-chat"], vision: true },
    Known { name: "anthropic", label: "Anthropic", base_url: "https://api.anthropic.com/v1", env: &["ANTHROPIC_API_KEY"], opencode_id: "anthropic", models: &["claude-sonnet-5-5", "claude-sonnet-4-5"], vision: true },
    Known { name: "openai", label: "OpenAI", base_url: "https://api.openai.com/v1", env: &["OPENAI_API_KEY"], opencode_id: "openai", models: &["gpt-4.1-mini", "gpt-4o-mini"], vision: true },
    Known { name: "google", label: "Google Gemini", base_url: "https://generativelanguage.googleapis.com/v1beta/openai", env: &["GEMINI_API_KEY", "GOOGLE_GENERATIVE_AI_API_KEY", "GOOGLE_API_KEY"], opencode_id: "google", models: &["gemini-2.5-flash", "gemini-2.0-flash"], vision: true },
    Known { name: "deepseek", label: "DeepSeek", base_url: "https://api.deepseek.com/v1", env: &["DEEPSEEK_API_KEY"], opencode_id: "deepseek", models: &["deepseek-chat"], vision: false },
    Known { name: "xai", label: "xAI Grok", base_url: "https://api.x.ai/v1", env: &["XAI_API_KEY"], opencode_id: "xai", models: &["grok-4-fast", "grok-3-mini"], vision: true },
    Known { name: "mistral", label: "Mistral", base_url: "https://api.mistral.ai/v1", env: &["MISTRAL_API_KEY"], opencode_id: "mistral", models: &["mistral-medium-latest", "mistral-large-latest"], vision: true },
    Known { name: "groq", label: "Groq", base_url: "https://api.groq.com/openai/v1", env: &["GROQ_API_KEY"], opencode_id: "groq", models: &["llama-3.3-70b-versatile"], vision: false },
    Known { name: "together", label: "Together AI", base_url: "https://api.together.xyz/v1", env: &["TOGETHER_API_KEY"], opencode_id: "togetherai", models: &[], vision: false },
    Known { name: "fireworks", label: "Fireworks AI", base_url: "https://api.fireworks.ai/inference/v1", env: &["FIREWORKS_API_KEY"], opencode_id: "fireworks-ai", models: &[], vision: false },
    Known { name: "cerebras", label: "Cerebras", base_url: "https://api.cerebras.ai/v1", env: &["CEREBRAS_API_KEY"], opencode_id: "cerebras", models: &[], vision: false },
    Known { name: "moonshot", label: "Moonshot (Kimi)", base_url: "https://api.moonshot.ai/v1", env: &["MOONSHOT_API_KEY"], opencode_id: "moonshotai", models: &[], vision: false },
    Known { name: "zai", label: "Z.ai (GLM)", base_url: "https://api.z.ai/api/paas/v4", env: &["ZHIPU_API_KEY", "ZAI_API_KEY"], opencode_id: "zai", models: &[], vision: false },
    Known { name: "qwen", label: "Alibaba Qwen", base_url: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1", env: &["DASHSCOPE_API_KEY"], opencode_id: "alibaba", models: &[], vision: false },
    Known { name: "huggingface", label: "Hugging Face", base_url: "https://router.huggingface.co/v1", env: &["HF_TOKEN", "HUGGINGFACE_API_KEY"], opencode_id: "huggingface", models: &[], vision: false },
    Known { name: "nvidia", label: "NVIDIA NIM", base_url: "https://integrate.api.nvidia.com/v1", env: &["NVIDIA_API_KEY"], opencode_id: "nvidia", models: &[], vision: false },
];

/// Model servers that run on this machine without a key.
const LOCAL: &[(&str, &str, &str)] = &[
    ("ollama", "Ollama", "http://localhost:11434/v1"),
    ("lmstudio", "LM Studio", "http://localhost:1234/v1"),
    ("vllm", "vLLM", "http://localhost:8000/v1"),
    ("llamacpp", "llama.cpp server", "http://localhost:8080/v1"),
    ("jan", "Jan", "http://localhost:1337/v1"),
];

/// What the scan found for one provider or program.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Works: a key the provider accepted, a server that answered, a program that is installed.
    Ready,
    /// A key was found but the provider rejected it (or could not be reached): not connected.
    Rejected(String),
    /// Nothing found.
    Missing,
}

#[derive(Debug, Clone)]
pub struct Finding {
    /// Provider name in Settings, or the program ("claude", "codex", "agy").
    pub name: String,
    pub label: String,
    pub kind: Kind,
    pub state: State,
    /// Where it came from: "OPENROUTER_API_KEY (login shell)", "opencode", "localhost:11434",
    /// the program's path.
    pub source: String,
    pub models: Vec<String>,
    /// The key itself, only when it must be copied (from opencode's auth.json).
    pub copy_key: Option<String>,
    /// The variable to read the key from, when it came from the environment.
    pub key_env: Option<String>,
    pub base_url: String,
    /// A coding agent's login was found (Claude, ChatGPT or Google sign-in).
    pub signed_in: bool,
    /// How it is signed in, as the program says: "Claude team plan", "ChatGPT", "API key".
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Cloud,
    Local,
    Agent,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    /// MCP servers set up in Claude Code, Claude Desktop, Cursor, Codex, opencode …
    pub mcp: Vec<crate::mcp_scan::McpFinding>,
    /// Lines for the engineer: what was connected and what changed.
    pub applied: Vec<String>,
}

impl Report {
    pub fn ready(&self, kind: Kind) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(move |f| f.kind == kind && f.state == State::Ready)
    }
    /// What an automatic set-up did, in a few lines for the engineer (shown once on Home after
    /// the first start): the model the agents will use, the coding agents and their sign-in,
    /// other providers, rejected keys, the plugins switched on, and what to do when nothing
    /// usable was found.
    pub fn setup_note(&self, s: &Settings) -> Vec<String> {
        let mut out = vec![];
        let agent = |name: &str| self.findings.iter().find(|f| f.kind == Kind::Agent && f.name == name);
        match s.provider(&s.default_provider) {
            Some(p) if p.is_cli() => {
                let exe = match p.base_url.as_str() {
                    "cli://agy" => "agy",
                    "cli://codex" => "codex",
                    _ => "claude",
                };
                let f = agent(exe);
                let how = f.filter(|f| f.signed_in).map(|f| if f.detail.is_empty() { "signed in".to_string() } else { format!("signed in: {}", f.detail) }).unwrap_or_else(|| "not signed in".into());
                out.push(format!("The agents use {} ({how}).", f.map(|f| f.label.clone()).unwrap_or_else(|| p.name.clone())));
            }
            // a key in the environment makes the provider look ready, but the scan may have
            // just seen that key rejected
            Some(p) if p.ready() && !p.unconfigured() && !self.findings.iter().any(|f| f.name == p.name && matches!(f.state, State::Rejected(_))) => out.push(format!("The agents use {} on {}.", if s.default_model.is_empty() { "its default model".to_string() } else { s.default_model.clone() }, p.name)),
            _ => out.push("No model is ready yet: add an API key, start Ollama or LM Studio, or sign in to Claude Code, Codex or Antigravity, then press Scan for providers in Settings › Models.".into()),
        }
        let agents: Vec<String> = self.ready(Kind::Agent).filter(|f| f.signed_in).map(|f| f.label.clone()).collect();
        if !agents.is_empty() {
            out.push(format!("Coding agents signed in: {}.", agents.join(", ")));
        }
        let unsigned: Vec<String> = self.ready(Kind::Agent).filter(|f| !f.signed_in).map(|f| f.label.clone()).collect();
        if !unsigned.is_empty() {
            out.push(format!("Installed but not signed in: {} (Sign in under Settings › Coding agents).", unsigned.join(", ")));
        }
        let others: Vec<String> = self.findings.iter().filter(|f| f.kind != Kind::Agent && f.state == State::Ready).map(|f| f.label.clone()).collect();
        if !others.is_empty() {
            out.push(format!("Model providers connected: {}.", others.join(", ")));
        }
        let bad: Vec<String> = self.findings.iter().filter_map(|f| if let State::Rejected(e) = &f.state { Some(format!("{} ({e})", f.label)) } else { None }).collect();
        if !bad.is_empty() {
            out.push(format!("Not connected: {}.", bad.join("; ")));
        }
        let on: Vec<&str> = s.plugins.iter().filter(|p| p.enabled).map(|p| p.name.as_str()).collect();
        out.push(if on.is_empty() { "No plugin programs were found; add them under Settings › Plugins & MCP.".to_string() } else { format!("Plugins switched on: {}.", on.join(", ")) });
        out
    }

    /// One line for the status bar.
    pub fn summary(&self) -> String {
        let names: Vec<&str> = self.findings.iter().filter(|f| f.state == State::Ready).map(|f| f.label.as_str()).collect();
        let bad: Vec<String> = self.findings.iter().filter_map(|f| matches!(f.state, State::Rejected(_)).then(|| f.label.clone())).collect();
        let mut s = if names.is_empty() { "Scan: no providers or coding agents found on this computer".to_string() } else { format!("Scan found {}", names.join(", ")) };
        if !self.mcp.is_empty() {
            s.push_str(&format!(", {} MCP servers in other programs", self.mcp.len()));
        }
        if !bad.is_empty() {
            s.push_str(&format!("; key rejected: {}", bad.join(", ")));
        }
        s
    }
}

// ---------------------------------------------------------------- environment

/// Variable names worth importing from the login environment: keys, endpoints, PATH.
fn wanted(name: &str) -> bool {
    name.ends_with("_API_KEY") || name.ends_with("_BASE_URL") || name == "OLLAMA_HOST" || name == "HF_TOKEN" || KNOWN.iter().any(|k| k.env.contains(&name))
}

/// Reads the login environment once and hands it to th-llm. Returns where it came from.
pub fn load_login_env() -> String {
    let (vars, from) = login_env();
    let n = vars.len();
    th_llm::set_login_env(vars);
    format!("{n} variables from {from}")
}

#[cfg(not(windows))]
fn login_env() -> (HashMap<String, String>, &'static str) {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| if cfg!(target_os = "macos") { "/bin/zsh".into() } else { "/bin/sh".into() });
    // -i reads ~/.zshrc / ~/.bashrc, -l the profile; env -0 keeps values with newlines intact
    let child = Command::new(&shell).args(["-ilc", "env -0"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return (HashMap::new(), "nothing (no login shell)") };
    let mut out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = vec![];
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_end(&mut buf);
        }
        buf
    });
    // a profile that waits for input or is very slow must not hold up the scan
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < Duration::from_secs(6) => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return (HashMap::new(), "nothing (the login shell did not answer in 6 s)");
            }
        }
    }
    let buf = reader.join().unwrap_or_default();
    (parse_env0(&buf), "the login shell")
}

#[cfg_attr(windows, allow(dead_code))]
fn parse_env0(buf: &[u8]) -> HashMap<String, String> {
    String::from_utf8_lossy(buf)
        .split('\0')
        .filter_map(|kv| kv.split_once('='))
        .filter(|(k, _)| wanted(k))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[cfg(windows)]
fn login_env() -> (HashMap<String, String>, &'static str) {
    let mut vars = HashMap::new();
    // machine first, so a user variable of the same name wins
    for key in [r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment", r"HKCU\Environment"] {
        let mut cmd = std::process::Command::new("reg");
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
        if let Ok(out) = cmd.args(["query", key]).output() {
            vars.extend(parse_reg(&String::from_utf8_lossy(&out.stdout)));
        }
    }
    (vars, "the Windows registry")
}

/// `reg query` lines: `    NAME    REG_SZ    value`.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_reg(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        for ty in ["REG_EXPAND_SZ", "REG_SZ"] {
            if let Some(i) = line.find(&format!("    {ty}    ")) {
                let name = line[..i].trim();
                let value = line[i + ty.len() + 8..].trim();
                if wanted(name) && !value.is_empty() {
                    out.insert(name.to_string(), value.to_string());
                }
                break;
            }
        }
    }
    out
}

/// Where a variable's value is: the process (inherited) or the login environment.
fn env_source(name: &str) -> Option<&'static str> {
    if std::env::var(name).map(|v| !v.trim().is_empty()).unwrap_or(false) {
        return Some("environment");
    }
    th_llm::env_var(name).map(|_| if cfg!(windows) { "registry" } else { "login shell" })
}

// ---------------------------------------------------------------- opencode

/// opencode keeps keys in `$XDG_DATA_HOME/opencode/auth.json` (`~/.local/share/opencode` on
/// macOS, Linux and Windows alike, as it uses the XDG folders everywhere).
fn opencode_auth_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".local").join("share"));
    base.join("opencode").join("auth.json")
}

/// Provider id → API key, for entries of type "api" (OAuth logins are opencode's own).
fn opencode_keys() -> HashMap<String, String> {
    let Ok(s) = std::fs::read_to_string(opencode_auth_path()) else { return HashMap::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) else { return HashMap::new() };
    v.as_object()
        .map(|o| {
            o.iter()
                .filter(|(_, e)| e.get("type").and_then(|t| t.as_str()) == Some("api"))
                .filter_map(|(id, e)| e.get("key").and_then(|k| k.as_str()).filter(|k| !k.trim().is_empty()).map(|k| (id.clone(), k.trim().to_string())))
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------- the scan

fn pick_model(preferred: &[&str], listed: &[String]) -> String {
    preferred.iter().find(|m| listed.iter().any(|l| l == *m)).map(|m| m.to_string()).or_else(|| preferred.first().filter(|_| listed.is_empty()).map(|m| m.to_string())).or_else(|| listed.first().cloned()).unwrap_or_default()
}

/// Looks at everything (in parallel, about 8 s at most) without changing the settings.
/// `settings` supplies keys typed in earlier and the coding agents' configured paths.
pub fn scan(settings: &Settings) -> Report {
    let oc = opencode_keys();
    let mut jobs: Vec<std::thread::JoinHandle<Finding>> = vec![];
    for k in KNOWN {
        // a key typed into Settings, an environment variable, opencode's saved key
        let typed = settings.providers.iter().find(|p| p.name == k.name && !p.api_key.trim().is_empty()).map(|p| p.api_key.trim().to_string());
        let from_env = k.env.iter().find_map(|v| th_llm::env_var(v).map(|key| (v.to_string(), key)));
        let (key, source, key_env, copy_key) = if let Some(t) = typed {
            (Some(t), "key in Settings".to_string(), None, None)
        } else if let Some((var, key)) = from_env {
            let src = format!("{var} ({})", env_source(&var).unwrap_or("environment"));
            (Some(key), src, Some(var), None)
        } else if let Some(key) = oc.get(k.opencode_id) {
            (Some(key.clone()), "opencode's saved key".to_string(), None, Some(key.clone()))
        } else {
            (None, String::new(), None, None)
        };
        let (name, label, base) = (k.name, k.label, k.base_url);
        jobs.push(std::thread::spawn(move || {
            let mut f = Finding { name: name.into(), label: label.into(), kind: Kind::Cloud, state: State::Missing, source, models: vec![], copy_key, key_env, base_url: base.into(), signed_in: false, detail: String::new() };
            if let Some(key) = key {
                match th_llm::probe_models(base, Some(&key), Duration::from_secs(8)) {
                    Ok(m) => {
                        f.state = State::Ready;
                        f.models = m;
                    }
                    Err(e) => f.state = State::Rejected(e.chars().take(160).collect()),
                }
            }
            f
        }));
    }
    let ollama_host = th_llm::env_var("OLLAMA_HOST").map(|h| if h.starts_with("http") { h } else { format!("http://{h}") });
    for (name, label, url) in LOCAL {
        let url = match (*name, &ollama_host) {
            ("ollama", Some(h)) => format!("{}/v1", h.trim_end_matches('/').trim_end_matches("/v1")),
            _ => url.to_string(),
        };
        let (name, label) = (*name, *label);
        jobs.push(std::thread::spawn(move || {
            let host = url.trim_start_matches("http://").trim_end_matches("/v1").to_string();
            let mut f = Finding { name: name.into(), label: label.into(), kind: Kind::Local, state: State::Missing, source: host, models: vec![], copy_key: None, key_env: None, base_url: url.clone(), signed_in: false, detail: String::new() };
            // a running server answers at once; a closed port fails at once
            if let Ok(m) = th_llm::probe_models(&url, None, Duration::from_millis(1500)) {
                f.state = State::Ready;
                f.models = m;
            }
            f
        }));
    }
    let mut findings: Vec<Finding> = jobs.into_iter().filter_map(|j| j.join().ok()).collect();
    // a local server with no model pulled cannot answer
    for f in findings.iter_mut().filter(|f| f.kind == Kind::Local && f.state == State::Ready && f.models.is_empty()) {
        f.state = State::Rejected("running, but no model is installed".into());
    }
    // each coding agent is asked for its own sign-in in parallel (as OpenBot does), so the
    // keychain, the Windows Credential Manager and expired logins are the program's business
    let agents: Vec<_> = [
        ("claude", "Claude Code", settings.claude_code.path.clone(), settings.claude_code.subscription),
        ("codex", "Codex", settings.codex.path.clone(), settings.codex.subscription),
        ("agy", "Antigravity", settings.agy.path.clone(), false),
    ]
    .into_iter()
    .map(|(exe, label, configured, subscription)| {
        std::thread::spawn(move || {
            let found = find_program(exe, &configured).or_else(|| find_program(exe, ""));
            let (signed_in, detail) = found.as_deref().map(|p| sign_in_status(exe, p, subscription)).unwrap_or((false, String::new()));
            (exe, label, found, signed_in, detail)
        })
    })
    .collect();
    for (exe, label, found, signed_in, detail) in agents.into_iter().filter_map(|j| j.join().ok()) {
        findings.push(Finding {
            name: exe.into(),
            label: label.into(),
            kind: Kind::Agent,
            state: if found.is_some() { State::Ready } else { State::Missing },
            source: found.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            models: vec![],
            copy_key: None,
            key_env: None,
            base_url: String::new(),
            signed_in,
            detail,
        });
    }
    Report { findings, mcp: crate::mcp_scan::scan_mcp(), applied: vec![] }
}

/// Runs a program with a time limit and returns (exit success, stdout + stderr), without a
/// console window on Windows. `strip` names variables to leave out of its environment.
fn run_quiet(prog: &std::path::Path, args: &[&str], strip: &[&str], limit: Duration) -> Option<(bool, String)> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(prog);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // node-based CLIs (claude, codex from npm) need their own folder on PATH to find node
    if let Some(dir) = prog.parent() {
        let mut parts = vec![dir.to_path_buf()];
        parts.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
        if cfg!(unix) {
            parts.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
        }
        if let Ok(p) = std::env::join_paths(parts) {
            cmd.env("PATH", p);
        }
    }
    for k in strip {
        cmd.env_remove(k);
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let mut child = cmd.spawn().ok()?;
    let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_string(&mut s);
        }
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let start = std::time::Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.success(),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    Some((ok, reader.join().unwrap_or_default()))
}

/// Variables that make Claude Code use an API key or another cloud instead of the Claude
/// login (OpenBot's list); left out when the agent runs on the subscription.
pub const CLAUDE_AUTH_OVERRIDES: &[&str] = &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX"];

/// Asks the program whether it is signed in: `claude auth status` (JSON), `codex login
/// status`. Antigravity has no status command, but `agy models` fetches the account's model
/// list from the server, which only a signed-in agy can; its login files are the fallback
/// when that does not answer in time. (On Windows agy keeps its login in the system's
/// credential store, so there are no login files to find.)
fn sign_in_status(exe: &str, prog: &std::path::Path, subscription: bool) -> (bool, String) {
    let limit = Duration::from_secs(10);
    match exe {
        "claude" => {
            let strip: &[&str] = if subscription { CLAUDE_AUTH_OVERRIDES } else { &[] };
            let Some((_, out)) = run_quiet(prog, &["auth", "status", "--json"], strip, limit) else { return (false, "status check timed out".into()) };
            parse_claude_status(&out)
        }
        "codex" => {
            let strip: &[&str] = if subscription { &["OPENAI_API_KEY"] } else { &[] };
            let Some((ok, out)) = run_quiet(prog, &["login", "status"], strip, limit) else { return (false, "status check timed out".into()) };
            parse_codex_status(ok, &out)
        }
        _ => {
            if let Some((ok, out)) = run_quiet(prog, &["models"], &[], Duration::from_secs(25)) {
                return parse_agy_models(ok, &out);
            }
            let home = dirs::home_dir().unwrap_or_default();
            let signed = [home.join(".antigravity"), home.join(".gemini").join("oauth_creds.json")].iter().any(|p| p.exists());
            (signed, if signed { "login files found".into() } else { String::new() })
        }
    }
}

fn parse_claude_status(out: &str) -> (bool, String) {
    let json = out.find('{').and_then(|i| serde_json::from_str::<serde_json::Value>(&out[i..]).ok());
    let Some(v) = json else { return (false, String::new()) };
    if v.get("loggedIn").and_then(|b| b.as_bool()) != Some(true) {
        return (false, String::new());
    }
    let method = v.get("authMethod").and_then(|m| m.as_str()).unwrap_or("");
    let plan = v.get("subscriptionType").and_then(|m| m.as_str()).unwrap_or("");
    let detail = match (method, plan) {
        ("claude.ai", p) if !p.is_empty() => format!("Claude {p} plan"),
        ("claude.ai", _) => "Claude account".into(),
        (m, _) if !m.is_empty() => m.replace('_', " "),
        _ => String::new(),
    };
    (true, detail)
}

/// `agy models`: one `id<TAB>name` line per model when signed in.
fn parse_agy_models(ok: bool, out: &str) -> (bool, String) {
    let n = out.lines().filter(|l| l.split_once('\t').is_some_and(|(id, name)| !id.trim().is_empty() && !id.contains(' ') && !name.trim().is_empty())).count();
    if !ok || n == 0 {
        return (false, String::new());
    }
    (true, format!("{n} models"))
}

fn parse_codex_status(ok: bool, out: &str) -> (bool, String) {
    let line = out.lines().map(str::trim).find(|l| l.starts_with("Logged in")).unwrap_or("");
    if !ok || line.is_empty() {
        return (false, String::new());
    }
    (true, line.trim_start_matches("Logged in using ").trim_start_matches("Logged in").trim().to_string())
}

/// The program's own sign-in, which opens the browser (OpenBot runs the same commands):
/// `claude auth login --claudeai`, `codex login`, `agy login`. Blocks until it finishes or
/// `limit` passes; returns the program's last words.
pub fn sign_in(exe: &str, configured: &str) -> Result<String, String> {
    let prog = find_program(exe, configured).ok_or_else(|| format!("'{exe}' is not installed"))?;
    let (args, strip): (&[&str], &[&str]) = match exe {
        "claude" => (&["auth", "login", "--claudeai"], CLAUDE_AUTH_OVERRIDES),
        "codex" => (&["login"], &["OPENAI_API_KEY"]),
        _ => (&["login"], &[]),
    };
    match run_quiet(&prog, args, strip, Duration::from_secs(300)) {
        Some((true, out)) => Ok(out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("signed in").trim().to_string()),
        Some((false, out)) => Err(out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("sign-in failed").trim().to_string()),
        None => Err("sign-in did not finish in 5 minutes".into()),
    }
}

/// The provider name of a coding agent's CLI provider.
fn agent_provider(exe: &str) -> &'static str {
    match exe {
        "codex" => "codex",
        "agy" => "antigravity",
        _ => "claude-code",
    }
}

/// Connects what the scan found: adds or updates each working provider, points the coding
/// agents at their programs, and, when the default or vision model cannot run, moves it to the
/// best working provider. Nothing that already works is changed, so a re-scan is safe.
pub fn apply(s: &mut Settings, r: &mut Report) {
    let added = crate::mcp_scan::apply_mcp(&mut s.plugins, &r.mcp);
    r.applied.extend(added.into_iter().map(|a| format!("plugin: {a}")));
    for f in r.findings.iter().filter(|f| f.state == State::Ready) {
        match f.kind {
            Kind::Cloud => {
                let k = KNOWN.iter().find(|k| k.name == f.name).expect("known provider");
                let i = match s.providers.iter().position(|p| p.name == f.name) {
                    Some(i) => i,
                    None => {
                        s.providers.push(Provider { name: f.name.clone(), base_url: k.base_url.into(), api_key: String::new(), key_env: k.env[0].into(), default_model: String::new(), vision: k.vision, thinking: "off".into(), kind: String::new() });
                        r.applied.push(format!("added {} ({})", f.label, f.source));
                        s.providers.len() - 1
                    }
                };
                let p = &mut s.providers[i];
                if let Some(v) = &f.key_env {
                    if p.api_key.trim().is_empty() && p.key_env != *v {
                        p.key_env = v.clone();
                    }
                }
                if let Some(key) = &f.copy_key {
                    if p.key().is_none() {
                        p.api_key = key.clone();
                        r.applied.push(format!("{}: key taken from opencode", f.label));
                    }
                }
                if p.default_model.trim().is_empty() || (!f.models.is_empty() && !f.models.contains(&p.default_model)) {
                    let m = pick_model(k.models, &f.models);
                    if !m.is_empty() && m != p.default_model {
                        p.default_model = m;
                    }
                }
            }
            Kind::Local => {
                let i = match s.providers.iter().position(|p| p.name == f.name || (p.base_url.trim_end_matches('/') == f.base_url && !p.is_cli())) {
                    Some(i) => i,
                    None => {
                        s.providers.push(Provider { name: f.name.clone(), base_url: f.base_url.clone(), api_key: String::new(), key_env: String::new(), default_model: String::new(), vision: false, thinking: "off".into(), kind: if f.name == "vllm" { "vllm".into() } else { String::new() } });
                        r.applied.push(format!("added {} at {}", f.label, f.source));
                        s.providers.len() - 1
                    }
                };
                let p = &mut s.providers[i];
                if p.base_url.trim_end_matches('/') != f.base_url {
                    p.base_url = f.base_url.clone();
                }
                // the preset's model may not be pulled: take one that is
                if !f.models.contains(&p.default_model) {
                    p.default_model = f.models.first().cloned().unwrap_or_default();
                }
            }
            Kind::Agent => {
                let cfg = match f.name.as_str() {
                    "codex" => &mut s.codex,
                    "agy" => &mut s.agy,
                    _ => &mut s.claude_code,
                };
                if find_program(&f.name, &cfg.path).is_none() {
                    cfg.path = f.source.clone();
                    r.applied.push(format!("{}: program set to {}", f.label, f.source));
                }
                if !cfg.enabled {
                    cfg.enabled = true;
                    r.applied.push(format!("{} switched on", f.label));
                }
                let pn = agent_provider(&f.name);
                if !s.providers.iter().any(|p| p.name == pn) {
                    s.providers.push(match pn {
                        "codex" => Provider::codex(),
                        "antigravity" => Provider::antigravity(),
                        _ => Provider::claude_code(),
                    });
                }
            }
        }
    }
    // the default model: keep it while it runs, else the first working provider in the order
    // cloud (catalogue order), signed-in coding agent, local server
    let findings = r.findings.clone();
    let works = |s: &Settings, name: &str| -> bool {
        let Some(p) = s.providers.iter().find(|p| p.name == name) else { return false };
        if p.is_cli() {
            let exe = match p.base_url.as_str() {
                "cli://codex" => "codex",
                "cli://agy" => "agy",
                _ => "claude",
            };
            return findings.iter().any(|f| f.name == exe && f.state == State::Ready && f.signed_in);
        }
        if p.unconfigured() {
            return false;
        }
        // a provider the scan looked at counts only if it answered
        match findings.iter().find(|f| f.name == name && f.kind != Kind::Agent) {
            Some(f) => f.state == State::Ready,
            None => p.ready() && !p.is_local(),
        }
    };
    let mut order: Vec<String> = KNOWN.iter().map(|k| k.name.to_string()).collect();
    order.extend(["claude-code", "codex", "antigravity"].map(String::from));
    order.extend(LOCAL.iter().map(|l| l.0.to_string()));
    if !works(s, &s.default_provider) {
        if let Some(n) = order.iter().find(|n| works(s, n)) {
            let p = s.providers.iter().find(|p| p.name == *n).expect("present");
            r.applied.push(format!("default model: {} {}", n, p.default_model));
            s.default_provider = n.clone();
            s.default_model = p.default_model.clone();
        }
    }
    let sees = |s: &Settings, n: &str| s.providers.iter().any(|p| p.name == n && p.vision && !p.is_cli());
    if !(works(s, &s.vision_provider) && sees(s, &s.vision_provider)) {
        if let Some(n) = order.iter().find(|n| works(s, n) && sees(s, n)) {
            let p = s.providers.iter().find(|p| p.name == *n).expect("present");
            r.applied.push(format!("vision model: {} {}", n, p.default_model));
            s.vision_provider = n.clone();
            s.vision_model = p.default_model.clone();
        }
    }
}

/// Whether to scan and connect on start: a new user (no settings file yet) or a default model
/// that cannot run (no key, program missing).
pub fn needs_auto_connect(s: &Settings, settings_existed: bool) -> bool {
    if !settings_existed {
        return true;
    }
    match s.provider(&s.default_provider) {
        None => true,
        Some(p) if p.is_cli() => {
            let exe = match p.base_url.as_str() {
                "cli://codex" => ("codex", &s.codex.path),
                "cli://agy" => ("agy", &s.agy.path),
                _ => ("claude", &s.claude_code.path),
            };
            find_program(exe.0, exe.1).is_none()
        }
        Some(p) => p.unconfigured() || !p.ready(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env0_keeps_only_keys_and_endpoints() {
        let m = parse_env0(b"HOME=/u\0OPENROUTER_API_KEY=sk-1\0MULTI=a\nb\0OLLAMA_HOST=0.0.0.0:11434\0HF_TOKEN=hf\0");
        assert_eq!(m.get("OPENROUTER_API_KEY").map(String::as_str), Some("sk-1"));
        assert_eq!(m.get("OLLAMA_HOST").map(String::as_str), Some("0.0.0.0:11434"));
        assert!(m.contains_key("HF_TOKEN"));
        assert!(!m.contains_key("HOME") && !m.contains_key("MULTI"));
    }

    #[test]
    fn reg_query_lines() {
        let t = "\r\nHKEY_CURRENT_USER\\Environment\r\n    Path    REG_EXPAND_SZ    %USERPROFILE%\\bin\r\n    GEMINI_API_KEY    REG_SZ    AIza x\r\n    TEMP    REG_EXPAND_SZ    C:\\t\r\n";
        let m = parse_reg(t);
        assert_eq!(m.get("GEMINI_API_KEY").map(String::as_str), Some("AIza x"));
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn the_setup_note_says_what_was_connected_and_what_to_do() {
        let agent = |name: &str, label: &str, signed_in: bool, detail: &str| Finding { name: name.into(), label: label.into(), kind: Kind::Agent, state: State::Ready, source: String::new(), models: vec![], copy_key: None, key_env: None, base_url: String::new(), signed_in, detail: detail.into() };
        let mut s = Settings::default();
        s.default_provider = "claude-code".into();
        s.default_model.clear();
        for p in s.plugins.iter_mut() {
            p.enabled = p.name == "tellus" || p.name == "cadcraft";
        }
        let r = Report { findings: vec![agent("claude", "Claude Code", true, "Claude team plan"), agent("agy", "Antigravity", false, "")], ..Default::default() };
        let n = r.setup_note(&s).join("\n");
        assert!(n.contains("The agents use Claude Code (signed in: Claude team plan)."), "{n}");
        assert!(n.contains("Coding agents signed in: Claude Code."), "{n}");
        assert!(n.contains("Installed but not signed in: Antigravity"), "{n}");
        assert!(n.contains("Plugins switched on: tellus, cadcraft."), "{n}");

        // nothing usable: say what to do
        let mut bare = Settings::default();
        for p in bare.plugins.iter_mut() {
            p.enabled = false;
        }
        let n = Report::default().setup_note(&bare).join("\n");
        assert!(n.starts_with("No model is ready yet"), "{n}");
        assert!(n.contains("No plugin programs were found"), "{n}");

        // a key that is there but was rejected is no model the agents can use
        let mut keyed = bare.clone();
        let name = keyed.default_provider.clone();
        if let Some(p) = keyed.providers.iter_mut().find(|p| p.name == name) {
            p.api_key = "sk-expired".into();
        }
        assert!(keyed.provider(&name).is_some_and(|p| p.ready()), "the key makes it look ready");
        let rejected = Finding { name: name.clone(), label: "OpenRouter".into(), kind: Kind::Cloud, state: State::Rejected("HTTP 401: API key expired.".into()), source: String::new(), models: vec![], copy_key: None, key_env: None, base_url: String::new(), signed_in: false, detail: String::new() };
        let n = Report { findings: vec![rejected], ..Default::default() }.setup_note(&keyed).join("\n");
        assert!(n.starts_with("No model is ready yet"), "{n}");
        assert!(n.contains("Not connected: OpenRouter (HTTP 401: API key expired.)"), "{n}");
    }

    #[test]
    fn sign_in_status_parsing() {
        let c = r#"{"loggedIn": true, "authMethod": "claude.ai", "subscriptionType": "team"}"#;
        assert_eq!(parse_claude_status(c), (true, "Claude team plan".to_string()));
        assert_eq!(parse_claude_status(r#"{"loggedIn": false}"#).0, false);
        assert_eq!(parse_claude_status("not json").0, false);
        assert_eq!(parse_codex_status(true, "Logged in using ChatGPT\n"), (true, "ChatGPT".to_string()));
        assert_eq!(parse_codex_status(false, "Not logged in").0, false);
        // agy models, as printed by agy 1.5 when signed in
        let agy = "Fetching available models...\ngemini-4-neon-high\tGemini 4 Neon (High)\ngemini-4-carbon-low\tGemini 4 Carbon (Low)\n";
        assert_eq!(parse_agy_models(true, agy), (true, "2 models".to_string()));
        assert_eq!(parse_agy_models(false, agy).0, false, "a failed run is not signed in");
        assert_eq!(parse_agy_models(true, "Fetching available models...\nError: please log in\tthen retry\n").0, false);
        assert_eq!(parse_agy_models(true, "").0, false);
    }

    #[test]
    fn model_choice() {
        let listed = vec!["a".to_string(), "gpt-4o-mini".to_string()];
        assert_eq!(pick_model(&["gpt-4.1-mini", "gpt-4o-mini"], &listed), "gpt-4o-mini");
        assert_eq!(pick_model(&["x"], &[]), "x");
        assert_eq!(pick_model(&[], &listed), "a");
    }

    fn ready(name: &str, kind: Kind, models: &[&str]) -> Finding {
        Finding { name: name.into(), label: name.into(), kind, state: State::Ready, source: "test".into(), models: models.iter().map(|m| m.to_string()).collect(), copy_key: None, key_env: None, base_url: "http://localhost:11434/v1".into(), signed_in: true, detail: String::new() }
    }

    #[test]
    fn apply_moves_a_dead_default_to_a_working_provider() {
        let mut s = Settings::default();
        // the default (openrouter) has no key in this test: the scan says so
        let mut dead = ready("openrouter", Kind::Cloud, &[]);
        dead.state = State::Missing;
        let mut r = Report { mcp: vec![], findings: vec![dead, ready("ollama", Kind::Local, &["llama3.2:3b"])], applied: vec![] };
        apply(&mut s, &mut r);
        assert_eq!(s.default_provider, "ollama");
        assert_eq!(s.default_model, "llama3.2:3b");
        let o = s.providers.iter().find(|p| p.name == "ollama").unwrap();
        assert_eq!(o.default_model, "llama3.2:3b");
    }

    #[test]
    fn apply_keeps_a_working_default_and_adds_a_new_cloud_provider() {
        let mut s = Settings::default();
        let mut g = ready("google", Kind::Cloud, &["gemini-2.5-flash"]);
        g.key_env = Some("GEMINI_API_KEY".into());
        let mut r = Report { mcp: vec![], findings: vec![ready("openrouter", Kind::Cloud, &[]), g], applied: vec![] };
        apply(&mut s, &mut r);
        assert_eq!(s.default_provider, "openrouter");
        let p = s.providers.iter().find(|p| p.name == "google").unwrap();
        assert_eq!((p.key_env.as_str(), p.default_model.as_str()), ("GEMINI_API_KEY", "gemini-2.5-flash"));
        assert!(p.api_key.is_empty(), "an environment key is not copied into the file");
    }
}
