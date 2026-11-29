//! The project folder as a tree (ported from Tigriden's `tree.rs` to egui): folders first, then
//! files, each folder read once when opened and re-read on Refresh or every few seconds, so
//! files the agents write appear on their own. Picking a file shows it in the viewer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText};

use crate::chrome::{self, tokens};
use crate::icons::{self, Icon};

#[derive(Debug, Clone)]
struct Entry {
    path: PathBuf,
    name: String,
    is_dir: bool,
    size: u64,
}

/// One visible row of the flattened tree.
struct Row {
    entry: Entry,
    depth: usize,
    open: bool,
}

pub struct FileTree {
    root: PathBuf,
    children: HashMap<PathBuf, Vec<Entry>>,
    expanded: HashSet<PathBuf>,
    read_at: Instant,
    pub selected: Option<PathBuf>,
    /// Shows the engine's own files (sessions/, chat-*.json, dot files).
    pub show_system: bool,
}

impl FileTree {
    pub fn new(root: PathBuf) -> FileTree {
        let mut expanded = HashSet::new();
        // the deliverable folders open at first
        for k in ["calcs", "drawings", "reports"] {
            expanded.insert(root.join(k));
        }
        FileTree { root, children: HashMap::new(), expanded, read_at: Instant::now(), selected: None, show_system: false }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Follows another project folder.
    pub fn set_root(&mut self, root: &Path) {
        if self.root != root {
            *self = FileTree::new(root.to_path_buf());
        }
    }

    pub fn refresh(&mut self) {
        self.children.clear();
        self.read_at = Instant::now();
    }

    fn system(name: &str, is_dir: bool) -> bool {
        name.starts_with('.') || (is_dir && name == "sessions") || (!is_dir && (name.starts_with("chat-") && name.ends_with(".json") || name == "project.json" || name == "chat.json"))
    }

    fn list(&mut self, dir: &Path) -> Vec<Entry> {
        let show_system = self.show_system;
        self.children
            .entry(dir.to_path_buf())
            .or_insert_with(|| {
                let mut v: Vec<Entry> = std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|e| {
                        let path = e.path();
                        let meta = e.metadata().ok()?;
                        let name = path.file_name()?.to_string_lossy().into_owned();
                        if !show_system && Self::system(&name, meta.is_dir()) {
                            return None;
                        }
                        Some(Entry { path, name, is_dir: meta.is_dir(), size: meta.len() })
                    })
                    .collect();
                v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
                v
            })
            .clone()
    }

    fn flatten(&mut self) -> Vec<Row> {
        let mut rows = vec![];
        let root = self.root.clone();
        self.walk(&root, 0, &mut rows);
        rows
    }

    fn walk(&mut self, dir: &Path, depth: usize, rows: &mut Vec<Row>) {
        for e in self.list(dir) {
            let open = e.is_dir && self.expanded.contains(&e.path);
            let path = e.path.clone();
            rows.push(Row { entry: e, depth, open });
            if open && depth < 12 {
                self.walk(&path, depth + 1, rows);
            }
        }
    }

    /// The tree. Returns the file picked this frame.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let t = tokens(ui);
        if self.read_at.elapsed() > Duration::from_secs(4) {
            self.refresh();
        }
        ui.ctx().request_repaint_after(Duration::from_secs(4));
        let mut picked = None;
        ui.horizontal(|ui| {
            if ui.small_button("Refresh").clicked() {
                self.refresh();
            }
            if ui.small_button(if cfg!(target_os = "macos") { "Show in Finder" } else { "Open folder" }).clicked() {
                chrome::open_path(&self.root);
            }
            if ui.checkbox(&mut self.show_system, "System files").on_hover_text("Also the engine's own files: sessions, chat transcripts, project.json").changed() {
                self.refresh();
            }
        });
        ui.add_space(4.0);
        let rows = self.flatten();
        if rows.is_empty() {
            ui.label(RichText::new("The folder is empty. Files the agents write and files you add appear here.").size(12.0).color(t.text_dim));
        }
        let mut toggle = None;
        for row in rows {
            let sel = self.selected.as_ref() == Some(&row.entry.path);
            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::click());
            if sel || resp.hovered() {
                ui.painter().rect_filled(r, 5.0, if sel { t.accent_soft } else { t.hover });
            }
            let x = r.left() + 8.0 + row.depth as f32 * 16.0;
            if row.entry.is_dir {
                let c = egui::pos2(x + 4.0, r.center().y);
                let pts = if row.open { vec![c + egui::vec2(-4.0, -2.0), c + egui::vec2(0.0, 2.5), c + egui::vec2(4.0, -2.0)] } else { vec![c + egui::vec2(-2.0, -4.0), c + egui::vec2(2.5, 0.0), c + egui::vec2(-2.0, 4.0)] };
                ui.painter().add(egui::Shape::line(pts, egui::Stroke::new(1.4_f32, t.text_dim)));
            }
            let icon = if row.entry.is_dir { Icon::Folder } else { Icon::FileText };
            icons::paint(ui, icon, egui::Rect::from_center_size(egui::pos2(x + 20.0, r.center().y), egui::Vec2::splat(14.0)), if row.entry.is_dir { t.accent_text } else { t.text_dim });
            let name_w = r.right() - (x + 32.0) - 60.0;
            let name = chrome::fit_text(ui, &row.entry.name, &egui::FontId::proportional(12.5), name_w.max(40.0));
            ui.painter().text(egui::pos2(x + 32.0, r.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(12.5), t.text);
            if !row.entry.is_dir {
                ui.painter().text(egui::pos2(r.right() - 6.0, r.center().y), egui::Align2::RIGHT_CENTER, human_size(row.entry.size), egui::FontId::proportional(10.5), t.text_faint);
            }
            let resp = resp.on_hover_text(row.entry.path.display().to_string());
            if resp.clicked() {
                if row.entry.is_dir {
                    toggle = Some(row.entry.path.clone());
                } else {
                    self.selected = Some(row.entry.path.clone());
                    picked = Some(row.entry.path.clone());
                }
            }
            if resp.double_clicked() && !row.entry.is_dir {
                chrome::open_path(&row.entry.path);
            }
            let path = row.entry.path.clone();
            resp.context_menu(|ui| {
                if ui.button("Open with the default program").clicked() {
                    chrome::open_path(&path);
                    ui.close_menu();
                }
                if ui.button(if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in folder" }).clicked() {
                    chrome::open_path(path.parent().unwrap_or(&path));
                    ui.close_menu();
                }
                if ui.button("Copy path").clicked() {
                    ui.ctx().copy_text(path.display().to_string());
                    ui.close_menu();
                }
            });
        }
        if let Some(d) = toggle {
            if !self.expanded.remove(&d) {
                self.expanded.insert(d);
            }
        }
        picked
    }
}

fn human_size(n: u64) -> String {
    match n {
        n if n < 1024 => format!("{n} B"),
        n if n < 1024 * 1024 => format!("{:.0} KB", n as f64 / 1024.0),
        n => format!("{:.1} MB", n as f64 / 1048576.0),
    }
}
