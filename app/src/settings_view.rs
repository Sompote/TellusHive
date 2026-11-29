//! Settings: model providers and keys, the default and vision models, the embedding model of
//! the standards library, Claude Code and Codex, skill folders, projects folder, theme. A
//! section rail on the left, one section's form at a time.

use std::sync::mpsc::{self, Receiver};

use th_harness::config::Settings;
use th_harness::external::find_program;
use th_kb::EmbedderConfig;
use eframe::egui::{self, Color32, RichText};

use crate::chrome::{self, tokens};
use crate::icons::{self, Icon};
use crate::plugins::split_args;
use crate::theme::medium_font;

const SECTIONS: [(Icon, &str, &str); 6] = [
    (Icon::Chat, "Models", "Which language model each agent uses, and the API keys"),
    (Icon::Library, "Standards library", "The pool of standards every project and bot chooses from: import, re-index and office rules, and how the library is searched"),
    (Icon::Plug, "Plugins & MCP", "The connections of the design office: MCP servers and programs the agents drive, and other agents that talk to your bots"),
    (Icon::Edit, "Coding agents", "Claude Code, Codex and Antigravity, as workers and as an agent's model"),
    (Icon::Book, "Skills", "The skills agents can be equipped with: add, write or remove them"),
    (Icon::Settings, "General", "Projects folder and appearance"),
];

/// The sections drawn by the app (they live beside the project pages that use them).
pub const LIBRARY: usize = 1;
pub const PLUGINS: usize = 2;

#[derive(Default)]
pub struct SettingsView {
    section: usize,
    models: std::collections::HashMap<String, Result<Vec<String>, String>>,
    models_rx: Option<Receiver<(String, Result<Vec<String>, String>)>>,
    claude_args: Option<String>,
    codex_args: Option<String>,
    agy_args: Option<String>,
    skills: Option<Vec<th_harness::skills::Skill>>,
    skills_changed: bool,
    skill_msg: String,
    new_skill_open: bool,
    new_skill: (String, String, String),
    /// Set by a Scan button; the app starts the scan and fills `last_scan`.
    pub scan_requested: bool,
    pub scanning: bool,
    pub last_scan: Option<th_harness::scan::Report>,
    /// A coding agent's sign-in running in the background (program name, result channel).
    signing_in: Option<(String, Receiver<Result<String, String>>)>,
    sign_in_msg: Option<String>,
}

/// The thinking levels a provider or an agent can choose.
const THINKING: [(&str, &str); 5] = [("", "model default"), ("off", "off (fastest)"), ("low", "low"), ("medium", "medium"), ("high", "high (most careful)")];

fn group(ui: &mut egui::Ui, title: &str, context: &str, add: impl FnOnce(&mut egui::Ui)) {
    let t = tokens(ui);
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(medium_font(14.0)));
        if !context.is_empty() {
            ui.label(RichText::new(context).size(12.0).color(t.text_faint));
        }
    });
    ui.add_space(4.0);
    egui::Frame::NONE.fill(t.card).stroke(egui::Stroke::new(1.0_f32, t.separator)).corner_radius(10).inner_margin(14).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
}

impl SettingsView {
    /// Starts the program's browser sign-in; a scan follows when it ends.
    fn start_sign_in(&mut self, ctx: &egui::Context, exe: &str, configured: String) {
        let (tx, rx) = mpsc::channel();
        let (name, ctx) = (exe.to_string(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(th_harness::scan::sign_in(&name, &configured));
            ctx.request_repaint();
        });
        self.sign_in_msg = Some(format!("Signing in to {exe}: finish in the browser window that opened…"));
        self.signing_in = Some((exe.to_string(), rx));
    }

    /// Checks the running sign-in; when it ends, asks for a new scan.
    fn poll_sign_in(&mut self) {
        let Some((name, rx)) = &self.signing_in else { return };
        let Ok(r) = rx.try_recv() else { return };
        self.sign_in_msg = Some(match r {
            Ok(m) => format!("{name}: {m}"),
            Err(e) => format!("{name}: sign-in failed: {e}"),
        });
        self.signing_in = None;
        self.scan_requested = true;
        self.scanning = true;
    }

    /// The argument fields are re-read from the settings (after a scan changed them).
    pub fn forget_args(&mut self) {
        self.claude_args = None;
        self.codex_args = None;
        self.agy_args = None;
    }

    /// The "Scan this computer" card: the button, and what the last scan found of these kinds.
    fn scan_ui(&mut self, ui: &mut egui::Ui, s: &Settings, agents: bool) {
        let configured = |n: &str| match n {
            "codex" => s.codex.path.clone(),
            "agy" => s.agy.path.clone(),
            _ => s.claude_code.path.clone(),
        };
        use th_harness::scan::{Kind, State};
        let about = if agents {
            "Finds Claude Code, Codex and Antigravity (agy) on PATH, in npm, nvm, Homebrew, winget and the installers' folders, sets their program paths and switches them on, and notes whether you are signed in."
        } else {
            "Finds API keys in your environment (also what your shell profile exports, or the Windows user variables), keys saved by opencode, and model servers running on this computer (Ollama, LM Studio, vLLM, llama.cpp, Jan). Each key is checked against the provider before it is connected; a rejected key is listed, not used. Keys from the environment stay there: the provider reads the variable."
        };
        group(ui, "Find on this computer", "auto connect", |ui| {
            let t = tokens(ui);
            ui.horizontal(|ui| {
                let label = if agents { "Scan for coding agents" } else { "Scan for providers" };
                if ui.add_enabled(!self.scanning, chrome::primary_button(label)).on_hover_text(about).clicked() {
                    self.scan_requested = true;
                    self.scanning = true;
                }
                if self.scanning {
                    ui.spinner();
                    ui.label(RichText::new("checking keys, servers and programs…").size(12.0).color(t.text_dim));
                }
            });
            chrome::hint(ui, about);
            let Some(r) = &self.last_scan else { return };
            let kinds: &[Kind] = if agents { &[Kind::Agent] } else { &[Kind::Cloud, Kind::Local] };
            let mut rows: Vec<_> = r.findings.iter().filter(|f| kinds.contains(&f.kind) && (agents || f.state != State::Missing)).collect();
            rows.sort_by_key(|f| match f.state {
                State::Ready => 0,
                State::Rejected(_) => 1,
                State::Missing => 2,
            });
            ui.add_space(6.0);
            if rows.is_empty() {
                ui.label(RichText::new("Nothing found: no provider keys and no model servers running. Enter a key below, or start Ollama or LM Studio and scan again.").size(12.0).color(t.text_dim));
            }
            let mut sign_in_name: Option<String> = None;
            for f in rows {
                let (colour, what) = match &f.state {
                    State::Ready if f.kind == Kind::Agent && f.signed_in => (t.ok, if f.detail.is_empty() { "signed in".to_string() } else { format!("signed in: {}", f.detail) }),
                    State::Ready if f.kind == Kind::Agent => (t.warn, "installed, not signed in".to_string()),
                    State::Ready if f.models.is_empty() => (t.ok, "connected".to_string()),
                    State::Ready => (t.ok, format!("connected, {} models", f.models.len())),
                    State::Rejected(e) => (t.error, e.clone()),
                    State::Missing => (t.text_faint, "not found".to_string()),
                };
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, colour);
                    ui.add_sized([130.0, 18.0], egui::Label::new(RichText::new(&f.label).font(medium_font(12.5))).truncate());
                    ui.label(RichText::new(what).size(12.0).color(if matches!(f.state, State::Rejected(_)) { t.error } else { t.text_dim }));
                    if f.kind == Kind::Agent && f.state == State::Ready && !f.signed_in {
                        let busy = self.signing_in.is_some();
                        if ui.add_enabled(!busy, egui::Button::new("Sign in")).on_hover_text(match f.name.as_str() {
                            "claude" => "Runs `claude auth login --claudeai`: your browser opens to sign in with your Claude account",
                            "codex" => "Runs `codex login`: your browser opens to sign in with your ChatGPT account",
                            _ => "Runs `agy login`: your browser opens to sign in with your Google account",
                        }).clicked() {
                            sign_in_name = Some(f.name.clone());
                        }
                    }
                    if !f.source.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&f.source).size(11.0).color(t.text_faint)).truncate());
                    }
                });
            }
            if let Some(n) = sign_in_name {
                self.start_sign_in(ui.ctx(), &n, configured(&n));
            }
            if let Some(msg) = &self.sign_in_msg {
                ui.label(RichText::new(msg).size(11.5).color(t.text_dim));
            }
            let Some(r) = &self.last_scan else { return };
            let applied: Vec<&String> = r.applied.iter().filter(|a| {
                let agent_line = ["Claude Code", "Codex", "Antigravity"].iter().any(|n| a.starts_with(n));
                agent_line == agents && !a.starts_with("plugin: ")
            }).collect();
            if !applied.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Changed: {}", applied.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("; "))).size(11.5).color(t.ok));
            }
        });
    }

    /// The scan card of Plugins & MCP: the button, and the MCP servers found in the other
    /// agent programs' settings with what happened to each.
    fn mcp_scan_ui(&mut self, ui: &mut egui::Ui, s: &Settings) {
        let about = "Finds the engineering programs TellusHive knows (Tellus, Tellus3D, TellusLEM, Pondus, Aedifex, Granum, Motus, ContinuaX, CADCraft) and the MCP servers you already use in Claude Code, Claude Desktop, Cursor, Windsurf, Gemini CLI, VS Code, opencode and Codex, and adds the new ones here. A program server is switched on when its program is on this computer; an HTTP server is added switched off, because most want a browser sign-in. The other programs' settings are only read.";
        group(ui, "Find on this computer", "auto connect", |ui| {
            let t = tokens(ui);
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.scanning, chrome::primary_button("Scan for plugins & MCP")).on_hover_text(about).clicked() {
                    self.scan_requested = true;
                    self.scanning = true;
                }
                if self.scanning {
                    ui.spinner();
                    ui.label(RichText::new("reading the other programs' MCP settings…").size(12.0).color(t.text_dim));
                }
            });
            chrome::hint(ui, about);
            let Some(r) = &self.last_scan else { return };
            ui.add_space(6.0);
            if r.mcp.is_empty() {
                ui.label(RichText::new("No MCP servers set up in Claude Code, Claude Desktop, Cursor, Windsurf, Gemini CLI, VS Code, opencode or Codex.").size(12.0).color(t.text_dim));
            }
            for f in &r.mcp {
                let in_list = s.plugins.iter().find(|p| p.name == f.server.name);
                let (colour, what) = match in_list {
                    Some(p) if p.enabled => (t.ok, "on".to_string()),
                    Some(_) if !f.note.is_empty() => (t.warn, format!("off: {}", f.note)),
                    Some(_) => (t.text_faint, "off".to_string()),
                    None => (t.text_faint, "already here under another name".to_string()),
                };
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, colour);
                    ui.add_sized([130.0, 18.0], egui::Label::new(RichText::new(&f.server.name).font(medium_font(12.5))).truncate());
                    ui.add_sized([110.0, 18.0], egui::Label::new(RichText::new(&f.from).size(11.5).color(t.text_faint)).truncate());
                    ui.add(egui::Label::new(RichText::new(what).size(12.0).color(t.text_dim)).truncate());
                });
            }
            let applied: Vec<&str> = r.applied.iter().filter_map(|a| a.strip_prefix("plugin: ")).collect();
            if !applied.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Changed: {}", applied.join("; "))).size(11.5).color(t.ok));
            }
        });
    }

    pub fn nav(&mut self, ui: &mut egui::Ui) {
        let t = tokens(ui);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, (icon, label, _)) in SECTIONS.iter().enumerate() {
            let on = self.section == i;
            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::click());
            let fill = if on { t.accent_soft } else if resp.hovered() { t.hover } else { Color32::TRANSPARENT };
            ui.painter().rect_filled(r, 8.0, fill);
            icons::paint(ui, *icon, egui::Rect::from_center_size(egui::pos2(r.left() + 20.0, r.center().y), egui::Vec2::splat(16.0)), if on { t.accent_text } else { t.text_dim });
            ui.painter().text(egui::pos2(r.left() + 40.0, r.center().y), egui::Align2::LEFT_CENTER, *label, if on { medium_font(13.0) } else { egui::FontId::proportional(13.0) }, if on { t.text } else { t.text_dim });
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.section = i;
            }
        }
        ui.add_space(16.0);
        ui.label(RichText::new(format!("Saved in {}", Settings::path().display())).size(11.0).color(t.text_faint));
    }

    /// Opens a section (`LIBRARY`, `PLUGINS`).
    pub fn show_section(&mut self, section: usize) {
        self.section = section;
    }

    /// Returns true when the settings changed. `app_section` draws the standards library and the
    /// plugins, which live in the app beside the project pages that switch them on.
    pub fn ui(&mut self, ui: &mut egui::Ui, s: &mut Settings, app_section: &mut dyn FnMut(usize, &mut egui::Ui, &mut Settings)) -> bool {
        let t = tokens(ui);
        let before = s.clone();
        self.poll_sign_in();
        if let Some(rx) = &self.models_rx {
            if let Ok((name, r)) = rx.try_recv() {
                self.models.insert(name, r);
                self.models_rx = None;
            }
        }
        let (_, title, about) = SECTIONS[self.section];
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(820.0);
            ui.label(RichText::new(title).font(medium_font(22.0)));
            ui.label(RichText::new(about).color(t.text_dim));
            match self.section {
                0 => self.models_ui(ui, s),
                LIBRARY => {
                    app_section(LIBRARY, ui, s);
                    embed_ui(ui, s);
                }
                PLUGINS => {
                    self.mcp_scan_ui(ui, s);
                    app_section(PLUGINS, ui, s);
                    bridge_ui(ui, s);
                }
                3 => self.external_ui(ui, s),
                4 => self.skills_ui(ui, s),
                _ => general_ui(ui, s),
            }
            ui.add_space(24.0);
        });
        *s != before
    }

    fn models_ui(&mut self, ui: &mut egui::Ui, s: &mut Settings) {
        let t = tokens(ui);
        let agy_path = s.agy.path.clone();
        self.scan_ui(ui, s, false);
        group(ui, "Default model", "for agents that do not choose one", |ui| {
            ui.horizontal(|ui| {
                chrome::row_label(ui, "Provider");
                egui::ComboBox::from_id_salt("def_prov").selected_text(&s.default_provider).width(200.0).show_ui(ui, |ui| {
                    for p in &s.providers {
                        ui.selectable_value(&mut s.default_provider, p.name.clone(), &p.name);
                    }
                });
            });
            chrome::field(ui, "Model", &mut s.default_model);
            chrome::hint(ui, "OpenRouter (default): deepseek/deepseek-v4.1-flash-1017 uses tools and reads images. DeepSeek direct: deepseek-chat or deepseek-reasoner.");
        });
        group(ui, "Vision", "reads pictures for text-only models", |ui| {
            ui.horizontal(|ui| {
                chrome::row_label(ui, "Provider");
                egui::ComboBox::from_id_salt("vis_prov").selected_text(&s.vision_provider).width(200.0).show_ui(ui, |ui| {
                    for p in &s.providers {
                        ui.selectable_value(&mut s.vision_provider, p.name.clone(), &p.name);
                    }
                });
            });
            chrome::field(ui, "Model", &mut s.vision_model);
            chrome::hint(ui, "DeepSeek's API cannot see images, so attached pictures are described by this model first. Without a key here, Claude Code reads them.");
        });
        for i in 0..s.providers.len() {
            let name = s.providers[i].name.clone();
            if s.providers[i].is_cli() {
                group(ui, &format!("Provider: {name}"), "no key", |ui| {
                    let program = match s.providers[i].base_url.as_str() {
                        "cli://codex" => "Codex",
                        "cli://agy" => "Antigravity",
                        _ => "Claude Code",
                    };
                    chrome::hint(ui, &format!("An agent with this provider runs {program} as its model, on your {program} login instead of an API key. {program} gets that agent's tools (calculations, standards, drawings, its plugins, delegate) through this program's MCP server. Its program path, arguments and time limit are under Coding agents."));
                    let (exe, cfg) = match program {
                        "Codex" => ("codex", &mut s.codex),
                        "Antigravity" => ("agy", &mut s.agy),
                        _ => ("claude", &mut s.claude_code),
                    };
                    ui.horizontal(|ui| {
                        chrome::row_label(ui, "Program");
                        ui.add_sized([ui.available_width() - 84.0, 28.0], egui::TextEdit::singleline(&mut cfg.path).hint_text(format!("empty = find '{exe}' on PATH")).vertical_align(egui::Align::Center).margin(egui::Margin::symmetric(8, 0)))
                            .on_hover_text("The program file, or the folder that holds it. The same setting as under Coding agents");
                        if ui.add_sized([76.0, 28.0], egui::Button::new("Browse…")).clicked() {
                            let mut dlg = rfd::FileDialog::new().set_title(format!("Where is {program}?"));
                            if cfg!(windows) {
                                dlg = dlg.add_filter("Program", &["exe", "cmd", "bat"]).add_filter("All files", &["*"]);
                            }
                            if let Some(f) = dlg.pick_file() {
                                cfg.path = f.display().to_string();
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        chrome::row_label(ui, "");
                        match find_program(exe, &cfg.path) {
                            Some(f) => ui.label(RichText::new(format!("found: {}", f.display())).size(11.5).color(t.ok)),
                            None if cfg.path.trim().is_empty() => ui.label(RichText::new(format!("'{exe}' not found on PATH: choose it with Browse…")).size(11.5).color(t.error)),
                            None => ui.label(RichText::new(format!("nothing named '{exe}' at this path")).size(11.5).color(t.error)),
                        };
                    });
                    let agy_path = s.agy.path.clone();
                    chrome::field(ui, "Model", &mut s.providers[i].default_model);
                    chrome::hint(ui, match program {
                        "Codex" => "Empty = Codex's default model.",
                        "Antigravity" => "Empty = Antigravity's default model.",
                        _ => "Empty = Claude Code's default; or sonnet, opus, haiku.",
                    });
                    if program == "Antigravity" {
                        ui.horizontal(|ui| {
                            chrome::row_label(ui, "");
                            if ui.add_enabled(self.models_rx.is_none(), egui::Button::new("List models")).on_hover_text("Runs `agy models`, which also checks that the program is found").clicked() {
                                let (tx, rx) = mpsc::channel();
                                self.models_rx = Some(rx);
                                let pc = s.providers[i].clone();
                                let ctx = ui.ctx().clone();
                                let agy = find_program("agy", &agy_path);
                                std::thread::spawn(move || {
                                    let r = th_llm::list_models(&pc, agy.as_deref());
                                    let _ = tx.send((pc.name.clone(), r));
                                    ctx.request_repaint();
                                });
                            }
                        });
                        match self.models.get(&name) {
                            Some(Ok(m)) => {
                                let p = &mut s.providers[i];
                                ui.horizontal(|ui| {
                                    chrome::row_label(ui, "");
                                    egui::ComboBox::from_id_salt(("models", i)).selected_text(format!("{} models: pick the default", m.len())).height(320.0).width(300.0).show_ui(ui, |ui| {
                                        for id in m {
                                            if ui.selectable_label(p.default_model == *id, id).clicked() {
                                                p.default_model = id.clone();
                                            }
                                        }
                                    });
                                });
                            }
                            Some(Err(e)) => {
                                ui.label(RichText::new(e).size(11.5).color(t.error));
                            }
                            None => {}
                        }
                    }
                });
                continue;
            }
            let has_key = s.providers[i].key().is_some();
            group(ui, &format!("Provider: {name}"), if has_key { "key set" } else { "" }, |ui| {
                let p = &mut s.providers[i];
                chrome::field(ui, "Base URL", &mut p.base_url);
                chrome::password(ui, "API key", &mut p.api_key).on_hover_text(format!("Stored in the settings file (owner-only), or set the environment variable {}.", p.key_env));
                chrome::field(ui, "Key variable", &mut p.key_env);
                chrome::field(ui, "Default model", &mut p.default_model);
                if p.is_vllm() {
                    chrome::hint(ui, if p.name == "vllm-vast" || !p.is_local() {
                        "vLLM on a rented GPU (Vast.ai). Base URL: http://<instance public IP>:<external port Vast maps to vLLM's port>/v1, from the instance's IP & port info. Start vLLM with --enable-auto-tool-choice --tool-call-parser <parser> so the agents can call tools, and with --api-key <key> (enter the same key here) because the port is open to the internet. Behind Vast's proxy the key is the instance's OPEN_BUTTON_TOKEN. Or tunnel it (ssh -L 8000:localhost:8000 ...) and use the local vllm provider. Empty Default model = the model the server serves."
                    } else {
                        "vLLM on this machine: vllm serve <model> --enable-auto-tool-choice --tool-call-parser <parser>. No key unless it was started with --api-key. Empty Default model = the model the server serves."
                    });
                }
                ui.horizontal(|ui| {
                    chrome::row_label(ui, "Thinking");
                    let shown = THINKING.iter().find(|(v, _)| *v == p.thinking).map_or(p.thinking.as_str(), |(_, l)| *l).to_string();
                    egui::ComboBox::from_id_salt(("prov_thinking", i)).selected_text(shown).width(200.0).show_ui(ui, |ui| {
                        for (v, l) in THINKING {
                            ui.selectable_value(&mut p.thinking, v.to_string(), l);
                        }
                    })
                    .response
                    .on_hover_text(if p.is_vllm() {
                        "Switched through the model's chat template (Qwen3, DeepSeek V3.1: on or off) and reasoning_effort (gpt-oss). Start vLLM with --reasoning-parser <parser> to see the thinking apart from the reply."
                    } else if p.base_url.contains("openrouter.ai") {
                        "How long the models think before each reply, for agents whose own Thinking is 'provider default'. Low keeps replies quick; raise it for hard design checks, or set it per agent in the Team layer."
                    } else {
                        "Sent through OpenRouter's reasoning setting, so it applies only to OpenRouter; this provider's API does not take it."
                    });
                });
                ui.horizontal(|ui| {
                    chrome::row_label(ui, "");
                    ui.checkbox(&mut p.vision, "Models accept images");
                    let mut vllm = p.is_vllm();
                    if ui.checkbox(&mut vllm, "vLLM server").on_hover_text("Thinking through the chat template, no output cap, no key needed unless the server has --api-key.").changed() {
                        p.kind = if vllm { "vllm".into() } else { String::new() };
                    }
                    if ui.add_enabled(self.models_rx.is_none(), egui::Button::new("List models")).clicked() {
                        let (tx, rx) = mpsc::channel();
                        self.models_rx = Some(rx);
                        let pc = p.clone();
                        let ctx = ui.ctx().clone();
                        let agy = find_program("agy", &agy_path);
                        std::thread::spawn(move || {
                            let r = th_llm::list_models(&pc, agy.as_deref());
                            let _ = tx.send((pc.name.clone(), r));
                            ctx.request_repaint();
                        });
                    }
                });
                match self.models.get(&name) {
                    Some(Ok(m)) => {
                        ui.horizontal(|ui| {
                            chrome::row_label(ui, "");
                            egui::ComboBox::from_id_salt(("models", i)).selected_text(format!("{} models: pick the default", m.len())).height(320.0).width(300.0).show_ui(ui, |ui| {
                                for id in m {
                                    if ui.selectable_label(p.default_model == *id, id).clicked() {
                                        p.default_model = id.clone();
                                    }
                                }
                            });
                        });
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).size(11.5).color(t.error));
                    }
                    None => {}
                }
            });
        }
        ui.add_space(6.0);
        if chrome::ghost_button(ui, "+ Provider (any OpenAI-compatible endpoint)").clicked() {
            let mut p = th_llm::Provider::openai();
            p.name = format!("custom{}", s.providers.len());
            p.key_env.clear();
            s.providers.push(p);
        }
    }

    fn external_ui(&mut self, ui: &mut egui::Ui, s: &mut Settings) {
        self.scan_ui(ui, s, true);
        for which in 0..3 {
            let (program, title) = [("claude", "Claude Code"), ("codex", "Codex"), ("agy", "Antigravity (agy)")][which];
            let found = find_program(program, [&s.claude_code.path, &s.codex.path, &s.agy.path][which]);
            let cfg = match which {
                0 => &mut s.claude_code,
                1 => &mut s.codex,
                _ => &mut s.agy,
            };
            let args_slot = match which {
                0 => &mut self.claude_args,
                1 => &mut self.codex_args,
                _ => &mut self.agy_args,
            };
            let ctxt = match &found {
                Some(p) => format!("found: {}", p.display()),
                None => "not found".into(),
            };
            group(ui, title, &ctxt, |ui| {
                let t = tokens(ui);
                chrome::switch_row(ui, if which == 2 { "Enabled (as an agent's model)" } else { "Enabled (as a worker tool and as an agent's model)" }, &mut cfg.enabled);
                if which < 2 {
                    chrome::switch_row(ui, if which == 0 { "Use my Claude subscription (ignore ANTHROPIC_API_KEY)" } else { "Use my ChatGPT subscription (ignore OPENAI_API_KEY)" }, &mut cfg.subscription);
                }
                ui.horizontal(|ui| {
                    chrome::row_label(ui, "Program");
                    ui.add_sized([ui.available_width() - 84.0, 28.0], egui::TextEdit::singleline(&mut cfg.path).hint_text(format!("empty = find '{program}' on PATH")).vertical_align(egui::Align::Center).margin(egui::Margin::symmetric(8, 0)))
                        .on_hover_text("The program file, or the folder that holds it. Empty = search PATH and the usual install folders");
                    if ui.add_sized([76.0, 28.0], egui::Button::new("Browse…")).clicked() {
                        let mut dlg = rfd::FileDialog::new().set_title(format!("Where is {title}?"));
                        if cfg!(windows) {
                            dlg = dlg.add_filter("Program", &["exe", "cmd", "bat"]).add_filter("All files", &["*"]);
                        }
                        if let Some(f) = dlg.pick_file() {
                            cfg.path = f.display().to_string();
                        }
                    }
                });
                if found.is_none() {
                    let msg = if cfg.path.trim().is_empty() {
                        format!("'{program}' is not on PATH or in the usual install folders. Install it, or choose the program with Browse….")
                    } else {
                        format!("Nothing named '{program}' at this path. Choose the program file itself, or the folder that holds it.")
                    };
                    ui.label(RichText::new(msg).size(11.5).color(t.error));
                }
                let txt = args_slot.get_or_insert_with(|| cfg.args.join(" "));
                if chrome::field(ui, "Arguments", txt).changed() {
                    cfg.args = split_args(txt);
                }
                ui.horizontal(|ui| {
                    chrome::row_label(ui, "Time limit");
                    ui.add_sized([100.0, 28.0], egui::DragValue::new(&mut cfg.timeout_min).range(1..=600).suffix(" min"));
                });
                chrome::hint(ui, match which {
                    0 => "Runs `claude -p` in the project's work folder with this program's tools as an MCP server. The default permission mode acceptEdits lets it edit files there but not run shell commands, unless you add e.g. --allowedTools Bash.",
                    1 => "Runs `codex exec` in the project's work folder (workspace-write sandbox) with this program's tools as an MCP server.",
                    _ => "Runs `agy acp` (Agent Client Protocol) on your Google login, with this program's tools handed to each session; your own agy set-up is not changed. It may read and use these tools; its own shell and file edits are refused, so it runs Python and saves files through the tools. Pick provider 'antigravity' for an agent or bot, and a model from List models.",
                });
            });
        }

    }
}

fn embed_ui(ui: &mut egui::Ui, s: &mut Settings) {
    group(ui, "Embedding", "how the standards library is searched", |ui| {
        let simple = matches!(s.embedder, EmbedderConfig::Hashed { .. });
        let openrouter = s.embedder.is_openrouter();
        if ui.radio(simple, "Simple: built-in, offline").clicked() && !simple {
            s.embedder = EmbedderConfig::Hashed { dim: 1024 };
        }
        if ui.radio(openrouter, "Embedding model through OpenRouter").clicked() && !openrouter {
            s.embedder = EmbedderConfig::openrouter(th_kb::OPENROUTER_EMBED_MODEL);
        }
        ui.add_space(6.0);
        match &mut s.embedder {
            EmbedderConfig::Hashed { .. } => {
                chrome::hint(ui, "Matches words, word pieces and clause numbers (feature-hashed n-grams with IDF, fused with BM25 keyword search). Free and offline, and good when the query names the clause or the exact term, but it does not understand meaning: 'uplift' does not find 'buoyancy'.");
            }
            EmbedderConfig::Api { base_url, model, .. } if base_url.contains("openrouter.ai") => {
                chrome::field(ui, "Model", model).on_hover_text("An embedding model on OpenRouter, e.g. baai/bge-m3, qwen/qwen3-embedding-8b, openai/text-embedding-3-large");
                let key = s.providers.iter().find(|p| p.name == "openrouter").and_then(|p| p.key()).is_some();
                if !key {
                    ui.label(egui::RichText::new("No OpenRouter key yet: add it under Providers.").size(12.0).color(chrome::tokens(ui).error));
                }
                chrome::hint(ui, "Semantic search: finds a clause by meaning as well as by its words, in Thai and English. baai/bge-m3 is multilingual and costs about USD 0.01 per million tokens, a fraction of a cent for a whole standard. Uses the OpenRouter key from Providers, and the standard's text is sent to OpenRouter to be embedded.");
            }
            EmbedderConfig::Api { base_url, model, .. } => {
                chrome::hint(ui, &format!("Currently a custom embedding API ({model} at {base_url}). Choose one of the two options above to replace it."));
            }
        }
        chrome::hint(ui, "Standards imported from now on use this setting. To change those already in the library, use Re-index above.");
    });
}

fn skill_folders_ui(ui: &mut egui::Ui, s: &mut Settings) {
    group(ui, "Skill folders", "each holds skill folders with SKILL.md", |ui| {
        let mut remove = None;
        for (i, d) in s.skill_dirs.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add_sized([ui.available_width() - 34.0, 28.0], egui::TextEdit::singleline(d).vertical_align(egui::Align::Center));
                if chrome::remove_button(ui, "Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            s.skill_dirs.remove(i);
        }
        if chrome::ghost_button(ui, "+ Folder").clicked() {
            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                s.skill_dirs.push(d.display().to_string());
            }
        }
        chrome::hint(ui, "The Claude skills format: a folder per skill with SKILL.md (front matter name and description) and its reference files. ~/.claude/skills is read by default.");
    });
}

impl SettingsView {
    /// The skills found, adding one (a folder, its SKILL.md, or a .skill / .zip file), writing a
    /// new one, and removing those in TellusHive's own folder.
    fn skills_ui(&mut self, ui: &mut egui::Ui, s: &mut Settings) {
        let t = tokens(ui);
        let own = th_harness::skills::own_dir();
        if self.skills.is_none() {
            self.skills = Some(th_harness::skills::scan(&s.skill_dirs));
        }
        let mut changed = false;
        group(ui, "Skills", &format!("{} found", self.skills.as_ref().map_or(0, Vec::len)), |ui| {
            let list = self.skills.clone().unwrap_or_default();
            if list.is_empty() {
                chrome::hint(ui, "No skills yet. Add one below, or write a new one.");
            }
            for k in &list {
                ui.horizontal(|ui| {
                    let room = (ui.available_width() - 40.0).max(80.0);
                    let mine = k.dir.parent().zip(own.canonicalize().ok()).is_some_and(|(p, o)| p.canonicalize().ok().as_deref() == Some(o.as_path()));
                    ui.vertical(|ui| {
                        ui.set_max_width(room);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new(chrome::fit_text(ui, &k.name, &medium_font(13.0), room)).font(medium_font(13.0)));
                        let where_ = if mine { "TellusHive".to_string() } else { k.dir.parent().map(|p| p.display().to_string()).unwrap_or_default() };
                        let line = format!("{} · {where_}", k.description);
                        ui.label(RichText::new(chrome::fit_text(ui, &line, &egui::FontId::proportional(11.5), room)).size(11.5).color(t.text_dim)).on_hover_text(format!("{}\n{}", k.description, k.dir.display()));
                    });
                    if mine {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if chrome::remove_button(ui, "Remove this skill").clicked() {
                                self.skill_msg = match th_harness::skills::remove(k, &own) {
                                    Ok(()) => format!("Removed '{}'.", k.name),
                                    Err(e) => e,
                                };
                                changed = true;
                            }
                        });
                    }
                });
                ui.add_space(4.0);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let mut picked: Option<std::path::PathBuf> = None;
                if chrome::ghost_button(ui, "+ Add skill folder…").on_hover_text("A folder with SKILL.md and its reference files").clicked() {
                    picked = rfd::FileDialog::new().pick_folder();
                }
                if chrome::ghost_button(ui, "+ Add .skill or .zip file…").clicked() {
                    picked = rfd::FileDialog::new().add_filter("Skill", &["skill", "zip", "md"]).pick_file();
                }
                if chrome::ghost_button(ui, "+ New skill").clicked() {
                    self.new_skill_open = !self.new_skill_open;
                }
                if let Some(p) = picked {
                    let mut r = th_harness::skills::install(&p, &own, false);
                    if matches!(&r, Err(e) if e.contains("already installed")) {
                        r = th_harness::skills::install(&p, &own, true).map(|k| th_harness::skills::Skill { name: format!("{} (replaced)", k.name), ..k });
                    }
                    self.skill_msg = match r {
                        Ok(k) => format!("Added '{}'. Equip it to agents in the Team layer, or leave their skills on 'all'.", k.name),
                        Err(e) => format!("Not added: {e}"),
                    };
                    changed = true;
                }
            });
            if self.new_skill_open {
                ui.add_space(6.0);
                chrome::field(ui, "Name", &mut self.new_skill.0);
                chrome::field(ui, "Description", &mut self.new_skill.1).on_hover_text("One sentence saying when to use it: agents choose skills by this line");
                ui.add(egui::TextEdit::multiline(&mut self.new_skill.2).hint_text("Instructions: the method, the clauses to follow, the checks to make, the output to give").desired_rows(6).desired_width(f32::INFINITY));
                if ui.add(chrome::primary_button("Create skill")).clicked() {
                    self.skill_msg = match th_harness::skills::create(&own, &self.new_skill.0, &self.new_skill.1, &self.new_skill.2) {
                        Ok(k) => {
                            self.new_skill = Default::default();
                            self.new_skill_open = false;
                            format!("Created '{}' in {}.", k.name, k.dir.display())
                        }
                        Err(e) => e,
                    };
                    changed = true;
                }
            }
            if !self.skill_msg.is_empty() {
                ui.label(RichText::new(&self.skill_msg).size(12.0).color(t.text_dim));
            }
            chrome::hint(ui, "Skills are added to TellusHive's own skills folder; those in other folders, such as ~/.claude/skills, are used but not changed here.");
        });
        if changed {
            if !s.skill_dirs.iter().any(|d| std::path::Path::new(d) == own.as_path()) {
                s.skill_dirs.insert(0, own.display().to_string());
            }
            self.skills = None;
            self.skills_changed = true;
        }
        skill_folders_ui(ui, s);
    }

    /// True once after skills were added or removed, so the app rescans them.
    pub fn take_skills_changed(&mut self) -> bool {
        std::mem::take(&mut self.skills_changed)
    }
}

fn general_ui(ui: &mut egui::Ui, s: &mut Settings) {
    group(ui, "Projects", "", |ui| {
        chrome::field(ui, "Folder", &mut s.projects_dir);
    });
    group(ui, "Models", "", |ui| {
        chrome::switch_row(ui, "Open the program's window when the agents work in a model", &mut s.open_models);
        chrome::hint(ui, "Aedifex follows the agents live. Pondus, Tellus and Tellus3D open when the task ends; open them again from Models to see a newer state.");
    });
    group(ui, "Python", "", |ui| {
        chrome::field(ui, "Python interpreter", &mut s.python);
        let found = th_harness::tools::find_python(s);
        chrome::hint(ui, &match found {
            Some(p) if s.python.trim().is_empty() => format!("Empty uses the first python3 found: {}. The run_python tool runs scripts in the project's work/ folder; switch it on per agent in Team.", p.display()),
            Some(p) => format!("Using {}.", p.display()),
            None => "No Python 3 found. Install it or give the full path to the interpreter.".to_string(),
        });
    });
    group(ui, "Agent limits", "", |ui| {
        let h = &mut s.harness;
        ui.horizontal(|ui| {
            chrome::row_label(ui, "Stop after failures");
            ui.add_sized([80.0, 28.0], egui::DragValue::new(&mut h.fail_limit).range(0..=20));
        });
        chrome::hint(ui, "An agent whose tool fails this many times in a row with the same error is stopped, and the coordinator is told why. 0 = never stop.");
        ui.horizontal(|ui| {
            chrome::row_label(ui, "Stalled reply");
            ui.add_sized([80.0, 28.0], egui::DragValue::new(&mut h.stall_s).range(0..=1800).suffix(" s"));
        });
        chrome::hint(ui, "A model reply that sends nothing for this long is abandoned and asked again. 0 = wait for ever.");
        ui.horizontal(|ui| {
            chrome::row_label(ui, "Longest reply");
            ui.add_sized([80.0, 28.0], egui::DragValue::new(&mut h.reply_limit_min).range(0..=120).suffix(" min"));
        });
        chrome::hint(ui, "One model reply that runs longer than this is abandoned and asked again. 0 = no limit. The time limit of a whole delegated task is set per agent in Team.");
    });
    group(ui, "Appearance", "", |ui| {
        chrome::switch_row(ui, "Dark theme", &mut s.dark);
    });
}

/// The MCP server of this window: other agents (Claude Code, Codex, agy, Claude Desktop,
/// ChatGPT or Grok through a tunnel) talk to the bots and teams through it.
fn bridge_ui(ui: &mut egui::Ui, s: &mut Settings) {
        let b = &mut s.bridge;
        group(ui, "Other agents connect here", &format!("MCP server · {}", b.url()), |ui| {
            chrome::switch_row(ui, "Let other agents talk to the bots and teams while TellusHive runs", &mut b.enabled);
            ui.horizontal(|ui| {
                chrome::row_label(ui, "Port");
                ui.add_sized([100.0, 28.0], egui::DragValue::new(&mut b.port).range(1024..=65535));
            });
            ui.horizontal(|ui| {
                chrome::row_label(ui, "Token");
                ui.add_sized([ui.available_width() - 110.0, 28.0], egui::TextEdit::singleline(&mut b.token).password(true).vertical_align(egui::Align::Center));
                if ui.button("New token").on_hover_text("Clients with the old token are turned away after the restart").clicked() {
                    b.token = th_harness::config::BridgeSettings::new_token();
                }
            });
            ui.horizontal(|ui| {
                chrome::row_label(ui, "");
                if ui.button("Copy client config").on_hover_text("MCP configuration with the URL and the token, for Claude Code, Claude Desktop, Cursor and others").clicked() {
                    let cfg = serde_json::json!({"mcpServers": {"tellushive": {"type": "http", "url": b.url(), "headers": {"Authorization": format!("Bearer {}", b.token)}}}});
                    ui.ctx().copy_text(serde_json::to_string_pretty(&cfg).unwrap_or_default());
                }
                if ui.button("Copy token").clicked() {
                    ui.ctx().copy_text(b.token.clone());
                }
            });
            chrome::hint(ui, "Tools offered: list_bots, list_teams, ask_bot and ask_team. A message lands in that bot's or team's chat in this window, so you see the work; the reply goes back to the agent when the run ends. The server listens on this computer only (127.0.0.1). Agents running here (Claude Code, Codex, agy, Claude Desktop) connect directly; ChatGPT and Grok run in the cloud and need a public HTTPS tunnel to this port. Changes apply when TellusHive restarts.");
        });
}
