//! Project mode: the project, its manager and its organisation.
//!
//! A project starts by choosing its project manager from the user's bots. The diagram then
//! shows the manager linked to the teams and bots that work on the project, each link
//! carrying the member's assignment (job description). Talking to the project talks to the
//! manager, who hands work only along these links (`th_harness::bots::project_team_spec`).
//! Projects are folders under the projects folder: new, open, save and delete (to the Trash)
//! from the left panel, and every file of the project is in the Files tab with its viewer.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use th_harness::bots::{project_team_spec, Bot};
use th_harness::project::{MemberKind, ProjectMember};
use th_harness::{Engine, Project, TeamSpec};

use super::{App, Ws};
use crate::chat::ChatView;
use crate::chrome::{self, hex_color};
use crate::icons::{self, Icon};
use crate::theme::{medium_font, Tokens};

const PM_NODE: Vec2 = Vec2::new(250.0, 84.0);
const NODE: Vec2 = Vec2::new(240.0, 74.0);

/// The manager's run of the open project: its engine (the diagram as a team) and the
/// conversation, kept in the project folder.
pub struct PmRun {
    pub engine: Arc<Engine>,
    pub chat: ChatView,
    pub dir: PathBuf,
    pub manager: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Node {
    Manager,
    Member(usize),
}

pub struct ProjectView {
    pub selected: Option<Node>,
    drag: Option<(Node, Vec2)>,
    pan: Vec2,
    /// The chooser of the project manager is open (also when one is chosen: "Change").
    pub picking: bool,
    /// The project folder waiting for a yes to go to the Trash.
    confirm_delete: Option<PathBuf>,
    new_name: String,
    projects: Vec<Project>,
    projects_at: Option<Instant>,
    teams: Vec<TeamSpec>,
    teams_at: Option<Instant>,
    /// When the run's team was last rebuilt from the diagram.
    spec_at: Option<Instant>,
    /// A project folder on its way to the Trash (the move runs off the window's thread).
    trashing: Option<std::sync::mpsc::Receiver<String>>,
    pub tree: crate::files::FileTree,
    /// A starter bot just made for someone with none, to become the project manager.
    starter: Option<String>,
}

impl Default for ProjectView {
    fn default() -> Self {
        ProjectView {
            selected: None,
            drag: None,
            pan: Vec2::new(40.0, 40.0),
            picking: false,
            confirm_delete: None,
            new_name: String::new(),
            projects: vec![],
            projects_at: None,
            teams: vec![],
            teams_at: None,
            spec_at: None,
            trashing: None,
            tree: crate::files::FileTree::new(PathBuf::new()),
            starter: None,
        }
    }
}

impl ProjectView {
    fn teams(&mut self) -> &[TeamSpec] {
        if self.teams_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            self.teams = TeamSpec::list();
            self.teams_at = Some(Instant::now());
        }
        &self.teams
    }
    fn projects(&mut self, root: &std::path::Path) -> &[Project] {
        if self.projects_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            self.projects = Project::list_in(root);
            self.projects_at = Some(Instant::now());
        }
        &self.projects
    }
    pub fn forget_projects(&mut self) {
        self.projects_at = None;
    }
    /// The run's team follows the diagram on the next frame.
    pub fn rebuild(&mut self) {
        self.spec_at = None;
    }
}

/// A free place for a new member: right of the manager, below the last member.
fn next_pos(members: &[ProjectMember], manager: [f32; 2]) -> [f32; 2] {
    let x = manager[0] + PM_NODE.x + 140.0;
    let y = members.iter().filter(|m| (m.pos[0] - x).abs() < 1.0).map(|m| m.pos[1] + 100.0).fold(manager[1] - 120.0, f32::max);
    [x, y.max(10.0)]
}

impl App {
    // ------------------------------------------------------------------ the manager's run

    pub(super) fn pview_busy(&self) -> bool {
        self.pview.trashing.is_some()
    }

    pub(super) fn pm_busy(&self) -> bool {
        self.pm.as_ref().is_some_and(|r| r.chat.busy())
    }

    /// Keeps the manager's run in step with the open project, its manager and its diagram.
    pub(super) fn sync_pm(&mut self) {
        let manager = self.project.info.manager.clone();
        let stale = self.pm.as_ref().is_some_and(|r| r.dir != self.project.dir || r.manager != manager);
        if stale && !self.pm_busy() {
            if let Some(r) = self.pm.take() {
                r.chat.save(&r.dir);
            }
        }
        if manager.is_empty() {
            return;
        }
        let teams = self.pview.teams().to_vec();
        let Some(spec) = project_team_spec(&self.project.info, &self.bots.bots, &teams) else { return };
        if self.pm.is_none() {
            let Some(bot) = self.bots.bots.iter().find(|b| b.id == manager) else { return };
            let settings = Bot::engine_settings(&self.settings, &self.bots.bots);
            let engine = Arc::new(Engine::new(settings, spec, self.project.clone(), self.engine.library.clone(), self.engine.plugins.clone()));
            if let Ok(mut k) = engine.chat_key.write() {
                *k = Project::MANAGER_CHAT_KEY.to_string();
            }
            let mut chat = ChatView::new(ChatView::load_file(&self.project.dir, Project::MANAGER_CHAT_FILE));
            chat.file = Project::MANAGER_CHAT_FILE.to_string();
            chat.bot = Some(crate::bots::look(bot));
            self.pm = Some(PmRun { engine, chat, dir: self.project.dir.clone(), manager });
            self.pview.spec_at = Some(Instant::now());
            return;
        }
        // the diagram, the bots and the teams may have changed: rebuild now and then
        if self.pview.spec_at.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.pview.spec_at = Some(Instant::now());
        if let Some(r) = &self.pm {
            if let Ok(mut t) = r.engine.team.write() {
                if *t != spec {
                    *t = spec;
                }
            }
            if let Ok(mut p) = r.engine.project.write() {
                p.info = self.project.info.clone();
            }
            let es = Bot::engine_settings(&self.settings, &self.bots.bots);
            if let Ok(mut s) = r.engine.settings.write() {
                if *s != es {
                    *s = es;
                }
            }
        }
    }

    /// The manager's conversation finished a step: save it, show what it made.
    pub(super) fn poll_pm(&mut self, ctx: &egui::Context) {
        let Some(r) = &mut self.pm else { return };
        if r.chat.poll() {
            r.chat.save(&r.dir);
            self.pview.tree.refresh();
            self.artifacts = self.project.artifacts();
        }
        for (_, p) in r.chat.new_artifacts.drain(..) {
            ctx.forget_image(&format!("file://{}", p.display()));
            self.viewer.show(p);
            self.pview.tree.refresh();
        }
        if let Some(p) = r.chat.open_request.take() {
            self.viewer.show(p);
        }
        r.chat.model_saves.clear();
        r.chat.open_model = None;
    }

    /// The manager's chat, docked on the right of the project pages.
    pub(super) fn pm_dock(&mut self, ctx: &egui::Context) {
        let t = Tokens::get(ctx);
        let max_w = (ctx.screen_rect().width() * 0.45).max(340.0);
        let name = self.bots.bots.iter().find(|b| b.id == self.project.info.manager).map(|b| b.display_name()).unwrap_or_default();
        let colours: Vec<(String, Color32)> = self.bots.bots.iter().map(|b| (b.display_name(), hex_color(&b.color, t.accent))).collect();
        let Some(r) = &mut self.pm else { return };
        egui::SidePanel::right("pm_chat").resizable(true).default_width(440.0).min_width(320.0).max_width(max_w).frame(chrome::dock_frame(ctx)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&name).font(medium_font(14.0)));
                ui.label(RichText::new("project manager").small().color(t.text_dim));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Hide").clicked() {
                        self.chat_open = false;
                    }
                    if ui.add_enabled(!r.chat.busy(), egui::Button::new("New conversation").small()).on_hover_text("Starts over; the old conversation's files stay in the project's sessions folder").clicked() {
                        r.chat.clear();
                        r.engine.new_conversation();
                        r.chat.save(&r.dir);
                    }
                });
            });
            let f = move |n: &str| colours.iter().find(|(k, _)| n.starts_with(k.as_str())).map(|(_, c)| *c).unwrap_or(Color32::from_rgb(120, 120, 130));
            let engine = r.engine.clone();
            r.chat.ui(ui, &engine, &f, false);
        });
    }

    // ------------------------------------------------------------------ the left panel

    fn projects_ui(&mut self, ui: &mut egui::Ui) {
        let t = Tokens::get(ui.ctx());
        let root = PathBuf::from(&self.settings.projects_dir);
        let busy = self.chat.busy() || self.pm_busy();
        let folder = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        chrome::explorer(ui, "Projects", &format!("in {folder}"), |ui| {
            ui.add(egui::Label::new(RichText::new(chrome::display_path(&root).display().to_string()).size(10.5).color(t.text_faint)).wrap()).on_hover_text("The projects folder (Settings › General)");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.pview.new_name).hint_text("new project name").desired_width((ui.available_width() - 64.0).max(80.0)));
                let ok = !self.pview.new_name.trim().is_empty() && !busy;
                if ui.add_enabled(ok, egui::Button::new("New")).on_hover_text("A new project folder; then choose its project manager").on_disabled_hover_text("Type a name (and stop a running task)").clicked() {
                    let name = std::mem::take(&mut self.pview.new_name);
                    match self.new_project_named(name.trim()) {
                        Ok(()) => {
                            self.pview.picking = true;
                            self.pview.selected = None;
                        }
                        Err(e) => self.status = e,
                    }
                    self.pview.forget_projects();
                }
            });
            ui.add_space(4.0);
            let list: Vec<(PathBuf, String, String)> = self.pview.projects(&root).iter().map(|p| (p.dir.clone(), p.info.name.clone(), p.info.description.clone())).collect();
            let current = self.project.dir.clone();
            let mut open = None;
            for (dir, name, desc) in &list {
                let on = *dir == current;
                let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 7.0, if on { t.accent_soft } else { t.hover });
                }
                icons::paint(ui, Icon::Folder, Rect::from_center_size(egui::pos2(r.left() + 16.0, r.center().y), Vec2::splat(15.0)), if on { t.accent_text } else { t.text_dim });
                let title = chrome::fit_text(ui, name, &medium_font(13.0), r.width() - 44.0);
                ui.painter().text(egui::pos2(r.left() + 32.0, r.center().y - if desc.is_empty() { 0.0 } else { 7.0 }), Align2::LEFT_CENTER, title, if on { medium_font(13.0) } else { FontId::proportional(13.0) }, t.text);
                if !desc.is_empty() {
                    let d = chrome::fit_text(ui, desc, &FontId::proportional(11.0), r.width() - 44.0);
                    ui.painter().text(egui::pos2(r.left() + 32.0, r.center().y + 8.0), Align2::LEFT_CENTER, d, FontId::proportional(11.0), t.text_faint);
                }
                let resp = resp.on_hover_text(dir.display().to_string());
                if resp.clicked() && !on {
                    open = Some(dir.clone());
                }
                let dir2 = dir.clone();
                resp.context_menu(|ui| {
                    if ui.button(chrome::show_in()).clicked() {
                        chrome::open_path(&dir2);
                        ui.close_menu();
                    }
                    if ui.button("Delete project…").clicked() {
                        self.pview.confirm_delete = Some(dir2.clone());
                        ui.close_menu();
                    }
                });
            }
            if list.is_empty() {
                ui.label(RichText::new("No projects in this folder yet.").size(12.0).color(t.text_dim));
            }
            if let Some(d) = open {
                if busy {
                    self.status = "Stop the running task before switching projects.".into();
                } else {
                    match Project::open(&d) {
                        Ok(p) => {
                            self.switch_project(p);
                            self.pview.selected = None;
                            self.pview.picking = false;
                        }
                        Err(e) => self.status = e,
                    }
                }
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Save").on_hover_text("Writes the project, its diagram and its conversations to its folder now (it also saves by itself)").clicked() {
                    self.chat.save(&self.project.dir);
                    if let Some(r) = &self.pm {
                        r.chat.save(&r.dir);
                    }
                    self.status = match self.project.save() {
                        Ok(()) => format!("Saved {} in {}", self.project.info.name, self.project.dir.display()),
                        Err(e) => e,
                    };
                    self.project_dirty = None;
                    self.pview.forget_projects();
                }
                if ui.add_enabled(!busy, egui::Button::new("Open folder…")).on_hover_text("Open any folder as a project, or make it one").clicked() {
                    if let Some(d) = rfd::FileDialog::new().set_directory(&root).pick_folder() {
                        match Project::open_or_create(&d) {
                            Ok(p) => self.switch_project(p),
                            Err(e) => self.status = e,
                        }
                        self.pview.forget_projects();
                    }
                }
                if ui.add_enabled(!busy, egui::Button::new(RichText::new("Delete…").color(t.error))).on_hover_text("Move this project's folder to the Trash").clicked() {
                    self.pview.confirm_delete = Some(self.project.dir.clone());
                }
            });
            if let Some(dir) = self.pview.confirm_delete.clone() {
                ui.add_space(6.0);
                egui::Frame::NONE.fill(t.error.gamma_multiply(0.08)).stroke(Stroke::new(1.0, t.error.gamma_multiply(0.5))).corner_radius(8).inner_margin(10).show(ui, |ui| {
                    let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    ui.label(RichText::new(format!("Move the project '{name}' and all its files to the {}?", if cfg!(windows) { "Recycle Bin" } else { "Trash" })).size(12.5));
                    ui.label(RichText::new(dir.display().to_string()).size(11.0).color(t.text_dim));
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new("Delete project").color(Color32::WHITE)).fill(t.error)).clicked() {
                            self.delete_project(&dir);
                            self.pview.confirm_delete = None;
                        }
                        if ui.button("Cancel").clicked() {
                            self.pview.confirm_delete = None;
                        }
                    });
                });
            }
        });
    }

    /// Moves a project to the Trash; the open project moves on to the next one first.
    fn delete_project(&mut self, dir: &std::path::Path) {
        if self.chat.busy() || self.pm_busy() {
            self.status = "Stop the running task first.".into();
            return;
        }
        if dir == self.project.dir {
            self.chat.save(&self.project.dir);
            if let Some(r) = self.pm.take() {
                r.chat.save(&r.dir);
            }
            let root = PathBuf::from(&self.settings.projects_dir);
            let next = Project::list_in(&root).into_iter().find(|p| p.dir != dir);
            let next = match next {
                Some(p) => Ok(p),
                None => Project::create(&self.unique_dir("Untitled"), th_harness::ProjectInfo { name: "Untitled".into(), ..Default::default() }),
            };
            match next {
                Ok(p) => self.switch_project(p),
                Err(e) => {
                    self.status = e;
                    return;
                }
            }
        }
        // a plugin still working in the folder keeps Windows from moving it
        self.engine.plugins.release(dir);
        let (tx, rx) = std::sync::mpsc::channel();
        let dir = dir.to_path_buf();
        std::thread::spawn(move || {
            let _ = tx.send(match Project::trash(&dir) {
                Ok(()) => format!("Moved {} to the {}", dir.display(), if cfg!(windows) { "Recycle Bin" } else { "Trash" }),
                Err(e) => e,
            });
        });
        self.status = "Moving the project to the Trash…".into();
        self.pview.trashing = Some(rx);
    }

    /// The Trash move finished: say so and list the projects again.
    pub(super) fn poll_trash(&mut self) {
        let Some(rx) = &self.pview.trashing else { return };
        if let Ok(msg) = rx.try_recv() {
            self.status = msg;
            self.pview.trashing = None;
            self.pview.forget_projects();
        }
    }

    fn manager_ui(&mut self, ui: &mut egui::Ui) {
        let t = Tokens::get(ui.ctx());
        chrome::explorer(ui, "Project manager", "", |ui| {
            match self.bots.bots.iter().find(|b| b.id == self.project.info.manager) {
                Some(b) => {
                    ui.horizontal(|ui| {
                        crate::bots::avatar(ui, &b.display_name(), hex_color(&b.color, t.accent), b.has_avatar().then(|| b.avatar_path()).as_deref(), 40.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(b.display_name()).font(medium_font(14.0)));
                            ui.label(RichText::new(b.engine_line(&self.settings, &self.bots.bots)).size(11.5).color(t.text_dim));
                        });
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Change…").clicked() {
                            self.pview.picking = true;
                        }
                        if ui.button("Talk to the manager").clicked() {
                            self.chat_open = true;
                        }
                    });
                }
                None => {
                    ui.label(RichText::new("Choose the bot that manages this project: it plans the work and hands it to the teams and bots on the diagram.").size(12.0).color(t.text_dim));
                    if ui.add(chrome::primary_button("Choose the project manager")).clicked() {
                        self.pview.picking = true;
                    }
                }
            }
        });
    }

    /// The selected member's assignment (job description) and its links.
    fn member_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let t = Tokens::get(ui.ctx());
        let mut changed = false;
        let Some(Node::Member(i)) = self.pview.selected else { return false };
        let Some(m) = self.project.info.members.get(i).cloned() else { return false };
        let (title, sub) = match m.kind {
            MemberKind::Bot => (self.bots.bots.iter().find(|b| b.id == m.id).map(|b| b.display_name()).unwrap_or_else(|| format!("{} (deleted bot)", m.id)), "bot"),
            MemberKind::Team => (m.id.clone(), "team"),
        };
        let mut remove = false;
        chrome::explorer(ui, &title, sub, |ui| {
            ui.label(RichText::new("Assignment (job description)").color(t.text_dim));
            let mut text = m.assignment.clone();
            if ui.add(egui::TextEdit::multiline(&mut text).hint_text("What this member does in the project, e.g. \"Pile capacity and settlement to EC7 from the borehole logs; report the design pile length\"").desired_rows(5).desired_width(f32::INFINITY)).changed() {
                self.project.info.members[i].assignment = text;
                changed = true;
            }
            ui.label(RichText::new("The project manager hands this member only work its assignment covers, and the member is told its assignment with every task.").size(11.0).color(t.text_faint));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                match m.kind {
                    MemberKind::Bot => {
                        if ui.button("Open the bot").clicked() {
                            self.bots.selected = Some(m.id.clone());
                            self.bots.office = false;
                            self.ws = Ws::Bots;
                        }
                    }
                    MemberKind::Team => {
                        if ui.button("Open the team").clicked() {
                            self.select_team(&m.id);
                            self.ws = Ws::Team;
                        }
                    }
                }
                if ui.button(RichText::new("Remove from project").color(t.error)).clicked() {
                    remove = true;
                }
            });
        });
        if remove {
            self.project.info.members.remove(i);
            self.pview.selected = None;
            changed = true;
        }
        changed
    }

    fn details_ui(&mut self, ui: &mut egui::Ui) -> bool {
        let t = Tokens::get(ui.ctx());
        let mut changed = false;
        chrome::explorer(ui, "Details", "", |ui| {
            changed |= chrome::field(ui, "Name", &mut self.project.info.name).changed();
            ui.add_space(4.0);
            ui.label(RichText::new("Description").color(t.text_dim));
            changed |= ui.add(egui::TextEdit::multiline(&mut self.project.info.description).hint_text("e.g. 4-storey RC office building on soft clay, Bangkok").desired_rows(2).desired_width(f32::INFINITY)).changed();
            ui.label(RichText::new("Notes every agent reads").color(t.text_dim));
            changed |= ui.add(egui::TextEdit::multiline(&mut self.project.info.notes).hint_text("Client, site, load assumptions, units, office rules…").desired_rows(4).desired_width(f32::INFINITY)).changed();
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(chrome::display_path(&self.project.dir).display().to_string()).monospace().size(11.0).color(t.text_faint)).wrap());
        });
        changed
    }

    // ------------------------------------------------------------------ the workspaces

    /// Project › Diagram: the projects, the manager, the selected member, the details; the
    /// manager chooser or the diagram in the middle.
    pub(super) fn project_mode_ws(&mut self, ctx: &egui::Context) {
        if self.project.info.manager.is_empty() || !self.bots.bots.iter().any(|b| b.id == self.project.info.manager) {
            self.pview.picking = true;
        }
        let mut changed = false;
        self.step_panel(ctx, |app, ui| {
            app.projects_ui(ui);
            app.manager_ui(ui);
            changed |= app.member_ui(ui);
            changed |= app.details_ui(ui);
        });
        if self.chat_open && self.pm.is_some() && !self.pview.picking {
            self.pm_dock(ctx);
        }
        egui::CentralPanel::default().frame(Self::canvas_frame(ctx)).show(ctx, |ui| {
            if self.pview.picking {
                changed |= self.manager_picker(ui);
            } else {
                changed |= self.diagram(ui);
            }
        });
        if changed {
            self.apply_project();
            self.pview.rebuild();
        }
    }

    /// Project › Files: the folder tree, and the picked file in the viewer.
    pub(super) fn files_ws(&mut self, ctx: &egui::Context) {
        let dir = self.project.dir.clone();
        self.pview.tree.set_root(&dir);
        self.step_panel(ctx, |app, ui| {
            if let Some(p) = app.pview.tree.ui(ui) {
                app.viewer.show(p);
            }
        });
        if self.chat_open && self.pm.is_some() {
            self.pm_dock(ctx);
        }
        egui::CentralPanel::default().frame(Self::canvas_frame(ctx).inner_margin(16)).show(ctx, |ui| {
            Self::dots(ui);
            if self.viewer.path.as_ref().is_some_and(|p| !p.starts_with(&dir)) {
                self.viewer.path = None;
            }
            self.viewer.ui(ui);
        });
    }

    /// "Who manages this project?": the bots as cards. Returns true when one was chosen.
    fn manager_picker(&mut self, ui: &mut egui::Ui) -> bool {
        Self::dots(ui);
        let t = Tokens::get(ui.ctx());
        let mut chosen = None;
        ui.add_space(36.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Who manages this project?").font(medium_font(24.0)));
            ui.label(RichText::new(format!("{}: the project manager plans the work and hands it to the teams and bots you link to it.", self.project.info.name)).color(t.text_dim));
            ui.add_space(20.0);
        });
        if self.bots.bots.is_empty() {
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("You have no bots yet. TellusHive can make a project manager for you, on the default model, or you can make your own bot in Bot mode.").color(t.text_dim));
                ui.add_space(6.0);
                if ui.add(chrome::primary_button("Make a project manager for me")).clicked() {
                    match self.bots.starter_manager() {
                        Ok(id) => self.pview.starter = Some(id),
                        Err(e) => self.status = e,
                    }
                }
                if ui.button("Go to Bot mode").clicked() {
                    self.ws = Ws::Bots;
                }
            });
            // the new bot becomes the manager below, as one chosen from the cards would
            if self.pview.starter.is_none() {
                return false;
            }
        }
        let w = 260.0;
        let avail = ui.available_width();
        let cols = ((avail - 40.0) / (w + 16.0)).floor().clamp(1.0, 4.0) as usize;
        let left = ((avail - cols as f32 * (w + 16.0)) / 2.0).max(16.0);
        let bots = self.bots.bots.clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for row in bots.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.add_space(left);
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for b in row {
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 112.0), Sense::click());
                        let on = b.id == self.project.info.manager;
                        chrome::soft_shadow(ui.painter(), r, &t);
                        ui.painter().rect_filled(r, 12.0, t.card);
                        ui.painter().rect_stroke(r, 12.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { t.accent } else if resp.hovered() { t.text_faint } else { t.separator }), egui::StrokeKind::Inside);
                        let ar = Rect::from_min_size(r.left_top() + Vec2::new(16.0, 16.0), Vec2::splat(44.0));
                        crate::bots::paint_avatar(ui, ar, &b.display_name(), hex_color(&b.color, t.accent), b.has_avatar().then(|| b.avatar_path()).as_deref());
                        ui.painter().text(r.left_top() + Vec2::new(72.0, 28.0), Align2::LEFT_CENTER, chrome::fit_text(ui, &b.display_name(), &medium_font(14.0), w - 86.0), medium_font(14.0), t.text);
                        let tag = if b.tagline.is_empty() { "Bot".to_string() } else { b.tagline.clone() };
                        ui.painter().text(r.left_top() + Vec2::new(72.0, 48.0), Align2::LEFT_CENTER, chrome::fit_text(ui, &tag, &FontId::proportional(12.0), w - 86.0), FontId::proportional(12.0), t.text_dim);
                        let g = ui.painter().layout(b.engine_line(&self.settings, &self.bots.bots), FontId::proportional(11.0), t.text_faint, w - 32.0);
                        ui.painter().galley(r.left_top() + Vec2::new(16.0, 74.0), g, t.text_faint);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            chosen = Some(b.id.clone());
                        }
                    }
                });
                ui.add_space(16.0);
            }
            if !self.project.info.manager.is_empty() {
                ui.vertical_centered(|ui| {
                    if ui.button("Keep the current manager").clicked() {
                        self.pview.picking = false;
                    }
                });
            }
        });
        let Some(id) = chosen.or_else(|| self.pview.starter.take()) else { return false };
        let info = &mut self.project.info;
        info.manager = id.clone();
        // the manager is not also a member
        info.members.retain(|m| !(m.kind == MemberKind::Bot && m.id == id));
        if info.manager_pos == [0.0, 0.0] {
            info.manager_pos = [60.0, 200.0];
        }
        self.pview.picking = false;
        self.pview.selected = Some(Node::Manager);
        self.chat_open = true;
        true
    }

    /// The diagram: the manager on the left, linked to each member by its assignment.
    fn diagram(&mut self, ui: &mut egui::Ui) -> bool {
        let t = Tokens::get(ui.ctx());
        let mut changed = false;
        let teams = self.pview.teams().to_vec();
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let p = ui.painter_at(rect);
        let step = 24.0;
        let mut x = rect.left() + self.pview.pan.x.rem_euclid(step);
        while x < rect.right() {
            let mut y = rect.top() + self.pview.pan.y.rem_euclid(step);
            while y < rect.bottom() {
                p.circle_filled(Pos2::new(x, y), 1.0, t.canvas_dot);
                y += step;
            }
            x += step;
        }
        let origin = rect.min + self.pview.pan;
        let info = &self.project.info;
        let pm_rect = Rect::from_min_size(origin + Vec2::new(info.manager_pos[0], info.manager_pos[1]), PM_NODE);
        let member_rects: Vec<Rect> = info.members.iter().map(|m| Rect::from_min_size(origin + Vec2::new(m.pos[0], m.pos[1]), NODE)).collect();
        let pointer = ui.input(|i| i.pointer.interact_pos()).filter(|pp| rect.contains(*pp));
        let hit = |pp: Pos2| -> Option<Node> {
            if let Some(i) = member_rects.iter().rposition(|r| r.contains(pp)) {
                return Some(Node::Member(i));
            }
            pm_rect.contains(pp).then_some(Node::Manager)
        };
        let close = |r: Rect| Rect::from_center_size(r.right_top() + Vec2::new(-14.0, 14.0), Vec2::splat(18.0));
        let hovered = pointer.and_then(hit);
        // the assignment labels on the links: click one to edit that member
        let mut label_rects: Vec<(usize, Rect)> = vec![];
        for (i, (m, r)) in info.members.iter().zip(&member_rects).enumerate() {
            let pts = crate::team::link_points(pm_rect, *r);
            let sel = self.pview.selected == Some(Node::Member(i));
            let col = match m.kind {
                MemberKind::Team => teams.iter().find(|tm| tm.name == m.id).and_then(|tm| tm.agent(&tm.coordinator)).map(|a| hex_color(&a.color, t.accent)).unwrap_or(t.accent),
                MemberKind::Bot => self.bots.bots.iter().find(|b| b.id == m.id).map(|b| hex_color(&b.color, t.accent)).unwrap_or(t.text_faint),
            };
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(pts, false, Color32::TRANSPARENT, Stroke::new(if sel { 3.0 } else { 1.8 }, if sel { t.accent } else { col })));
            let e = pts[3];
            p.add(egui::Shape::convex_polygon(vec![e, e + Vec2::new(-9.0, -5.0), e + Vec2::new(-9.0, 5.0)], if sel { t.accent } else { col }, Stroke::NONE));
            let mid = crate::team::bezier(&pts, 0.5);
            let text = if m.assignment.trim().is_empty() { "+ assignment".to_string() } else { m.assignment.trim().lines().next().unwrap_or("").to_string() };
            // the label fits the gap between the boxes, so it never runs under them
            let gap = (r.left() - pm_rect.right() - 24.0).clamp(60.0, 220.0);
            let shown = chrome::fit_text(ui, &text, &FontId::proportional(11.5), gap - 16.0);
            let g = p.layout_no_wrap(shown, FontId::proportional(11.5), if m.assignment.trim().is_empty() { t.text_faint } else { t.text });
            let lr = Rect::from_center_size(mid, g.size() + Vec2::new(16.0, 8.0));
            p.rect_filled(lr, 10.0, t.card);
            p.rect_stroke(lr, 10.0, Stroke::new(1.0, if sel { t.accent } else { col.gamma_multiply(0.6) }), egui::StrokeKind::Inside);
            p.galley(lr.min + Vec2::new(8.0, 4.0), g, t.text);
            label_rects.push((i, lr));
        }
        let on_label = pointer.and_then(|pp| label_rects.iter().find(|(_, r)| r.contains(pp)).map(|(i, _)| *i));

        // the manager
        if let Some(b) = self.bots.bots.iter().find(|b| b.id == info.manager) {
            let sel = self.pview.selected == Some(Node::Manager);
            chrome::soft_shadow(&p, pm_rect, &t);
            p.rect_filled(pm_rect, 12.0, t.card);
            p.rect_stroke(pm_rect, 12.0, if sel { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.field_border) }, egui::StrokeKind::Inside);
            let ar = Rect::from_min_size(pm_rect.left_top() + Vec2::new(14.0, 18.0), Vec2::splat(48.0));
            crate::bots::paint_avatar(ui, ar, &b.display_name(), hex_color(&b.color, t.accent), b.has_avatar().then(|| b.avatar_path()).as_deref());
            p.text(pm_rect.left_top() + Vec2::new(74.0, 26.0), Align2::LEFT_CENTER, chrome::fit_text(ui, &b.display_name(), &medium_font(14.5), PM_NODE.x - 88.0), medium_font(14.5), t.text);
            p.text(pm_rect.left_top() + Vec2::new(74.0, 46.0), Align2::LEFT_CENTER, "Project manager  ★", FontId::proportional(12.0), t.accent_text);
            p.text(pm_rect.left_top() + Vec2::new(74.0, 64.0), Align2::LEFT_CENTER, format!("{} members", info.members.len()), FontId::proportional(11.0), t.text_faint);
        }
        // the members
        for (i, (m, r)) in info.members.iter().zip(&member_rects).enumerate() {
            let sel = self.pview.selected == Some(Node::Member(i));
            chrome::soft_shadow(&p, *r, &t);
            p.rect_filled(*r, 10.0, t.card);
            p.rect_stroke(*r, 10.0, if sel { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.field_border) }, egui::StrokeKind::Inside);
            let ar = Rect::from_min_size(r.left_top() + Vec2::new(12.0, 15.0), Vec2::splat(42.0));
            let (title, sub, extra) = match m.kind {
                MemberKind::Bot => match self.bots.bots.iter().find(|b| b.id == m.id) {
                    Some(b) => {
                        crate::bots::paint_avatar(ui, ar, &b.display_name(), hex_color(&b.color, t.accent), b.has_avatar().then(|| b.avatar_path()).as_deref());
                        (b.display_name(), "Bot".to_string(), if b.tagline.is_empty() { String::new() } else { b.tagline.clone() })
                    }
                    None => {
                        crate::bots::paint_avatar(ui, ar, "?", t.text_faint, None);
                        (m.id.clone(), "Bot (deleted)".to_string(), String::new())
                    }
                },
                MemberKind::Team => {
                    let tm = teams.iter().find(|tm| tm.name == m.id);
                    let col = tm.and_then(|tm| tm.agent(&tm.coordinator)).map(|a| hex_color(&a.color, t.accent)).unwrap_or(t.text_faint);
                    p.rect_filled(ar.shrink(2.0), 10.0, col.gamma_multiply(if t.dark { 0.35 } else { 0.18 }));
                    icons::paint(ui, Icon::Users, ar.shrink(11.0), col);
                    let n = tm.map(|tm| tm.agents.len()).unwrap_or(0);
                    (m.id.clone(), if tm.is_some() { format!("Team · {n} agents") } else { "Team (deleted)".to_string() }, String::new())
                }
            };
            p.text(r.left_top() + Vec2::new(64.0, 22.0), Align2::LEFT_CENTER, chrome::fit_text(ui, &title, &medium_font(13.5), NODE.x - 90.0), medium_font(13.5), t.text);
            p.text(r.left_top() + Vec2::new(64.0, 40.0), Align2::LEFT_CENTER, sub, FontId::proportional(11.5), t.text_dim);
            if !extra.is_empty() {
                p.text(r.left_top() + Vec2::new(64.0, 57.0), Align2::LEFT_CENTER, chrome::fit_text(ui, &extra, &FontId::proportional(11.0), NODE.x - 76.0), FontId::proportional(11.0), t.text_faint);
            }
            if hovered == Some(Node::Member(i)) && self.pview.drag.is_none() {
                let cb = close(*r);
                let on = pointer.is_some_and(|pp| cb.contains(pp));
                if on {
                    p.circle_filled(cb.center(), 9.0, t.error.gamma_multiply(0.15));
                }
                let cc = if on { t.error } else { t.text_faint };
                let d = 3.5;
                p.line_segment([cb.center() + Vec2::new(-d, -d), cb.center() + Vec2::new(d, d)], Stroke::new(1.6, cc));
                p.line_segment([cb.center() + Vec2::new(-d, d), cb.center() + Vec2::new(d, -d)], Stroke::new(1.6, cc));
            }
        }
        if info.members.is_empty() {
            let g = p.layout("Add the teams and bots that work on this project with + Team and + Bot above, then write each one's assignment.".to_string(), FontId::proportional(13.0), t.text_dim, 300.0);
            p.galley(pm_rect.right_top() + Vec2::new(60.0, 10.0), g, t.text_dim);
        }

        // pointer: drag a node, pan the canvas, select, remove
        if resp.drag_started() {
            if let Some(pp) = resp.interact_pointer_pos() {
                self.pview.drag = hit(pp).map(|n| {
                    let pos = match n {
                        Node::Manager => self.project.info.manager_pos,
                        Node::Member(i) => self.project.info.members[i].pos,
                    };
                    (n, (origin + Vec2::new(pos[0], pos[1])) - pp)
                });
                if let Some((n, _)) = self.pview.drag {
                    self.pview.selected = Some(n);
                }
            }
        }
        if resp.dragged() {
            match (self.pview.drag, resp.interact_pointer_pos()) {
                (Some((n, off)), Some(pp)) => {
                    let v = pp + off - origin;
                    let pos = [v.x.max(-2000.0), v.y.max(-2000.0)];
                    match n {
                        Node::Manager => self.project.info.manager_pos = pos,
                        Node::Member(i) => self.project.info.members[i].pos = pos,
                    }
                }
                _ => self.pview.pan += resp.drag_delta(),
            }
        }
        if resp.drag_stopped() && self.pview.drag.take().is_some() {
            changed = true;
        }
        if resp.clicked() {
            let pp = resp.interact_pointer_pos();
            let removing = pp.and_then(|pp| match hit(pp) {
                Some(Node::Member(i)) if close(member_rects[i]).contains(pp) => Some(i),
                _ => None,
            });
            if let Some(i) = removing {
                self.project.info.members.remove(i);
                self.pview.selected = None;
                changed = true;
            } else if let Some(i) = on_label {
                self.pview.selected = Some(Node::Member(i));
            } else {
                self.pview.selected = pp.and_then(hit);
            }
        }
        if resp.double_clicked() && hovered == Some(Node::Manager) {
            self.chat_open = true;
        }

        // the toolbar: add a team or a bot, talk to the manager
        let bar = Rect::from_min_size(rect.left_top() + Vec2::new(16.0, 14.0), Vec2::new(rect.width() - 32.0, 40.0));
        let mut add: Option<ProjectMember> = None;
        let pos = next_pos(&self.project.info.members, self.project.info.manager_pos);
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bar), |ui| {
            chrome::float_frame(ui.ctx()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.project.info.name).font(medium_font(13.5)));
                    chrome::strip_divider(ui);
                    ui.menu_button("+ Team", |ui| {
                        ui.set_min_width(220.0);
                        for tm in &teams {
                            let there = self.project.info.members.iter().any(|m| m.kind == MemberKind::Team && m.id == tm.name);
                            if ui.add_enabled(!there, egui::Button::new(format!("{}  ·  {} agents", tm.name, tm.agents.len()))).clicked() {
                                add = Some(ProjectMember { kind: MemberKind::Team, id: tm.name.clone(), assignment: String::new(), pos });
                                ui.close_menu();
                            }
                        }
                        if teams.is_empty() {
                            ui.label("No saved teams: make one in Bot mode › Teams");
                        }
                    });
                    ui.menu_button("+ Bot", |ui| {
                        ui.set_min_width(220.0);
                        let mut any = false;
                        for b in &self.bots.bots {
                            if b.id == self.project.info.manager {
                                continue;
                            }
                            any = true;
                            let there = self.project.info.members.iter().any(|m| m.kind == MemberKind::Bot && m.id == b.id);
                            let label = if b.tagline.is_empty() { b.display_name() } else { format!("{}  ·  {}", b.display_name(), b.tagline) };
                            if ui.add_enabled(!there, egui::Button::new(label)).clicked() {
                                add = Some(ProjectMember { kind: MemberKind::Bot, id: b.id.clone(), assignment: String::new(), pos });
                                ui.close_menu();
                            }
                        }
                        if !any {
                            ui.label("No other bots: make one in Bot mode");
                        }
                    });
                    chrome::strip_divider(ui);
                    let label = if self.chat_open { "Hide the manager's chat" } else { "Talk to the manager" };
                    if ui.add(chrome::primary_button(label)).clicked() {
                        self.chat_open = !self.chat_open;
                    }
                    if self.pm_busy() {
                        ui.spinner();
                        if let Some(r) = &self.pm {
                            ui.label(RichText::new(r.chat.current_agent()).size(12.0).color(t.text_dim));
                        }
                    }
                });
            });
        });
        if let Some(m) = add {
            self.project.info.members.push(m);
            self.pview.selected = Some(Node::Member(self.project.info.members.len() - 1));
            changed = true;
        }
        let hint = Rect::from_min_size(rect.left_bottom() + Vec2::new(16.0, -26.0), Vec2::new(rect.width() - 32.0, 20.0));
        ui.painter().text(hint.left_center(), Align2::LEFT_CENTER, "Drag a box to move it · drag the canvas to pan · click a member or its assignment to edit it · double-click the manager to talk", FontId::proportional(11.5), t.text_faint);
        changed
    }
}
