//! PDF pages in the viewer, rendered with hayro on a worker thread (the page rasteriser of
//! Tigriden's viewer): pages arrive one by one as textures and are drawn fitted to the pane
//! width, so a long report is readable at once without leaving the app.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, Color32};

/// Pixel width pages are rendered at; the pane scales them.
const RENDER_W: u32 = 1400;
/// More pages than this are left to the PDF reader.
const MAX_PAGES: usize = 80;

enum Msg {
    Count(usize),
    Page(usize, egui::ColorImage),
    Failed(String),
}

pub struct PdfDoc {
    path: PathBuf,
    rx: Receiver<Msg>,
    pages: Vec<Option<egui::TextureHandle>>,
    total: usize,
    pub error: Option<String>,
}

impl PdfDoc {
    pub fn open(path: &Path, ctx: &egui::Context) -> PdfDoc {
        let (tx, rx) = mpsc::channel();
        let (p, ctx2) = (path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let send = |m: Msg| {
                let ok = tx.send(m).is_ok();
                ctx2.request_repaint();
                ok
            };
            let Ok(bytes) = std::fs::read(&p) else {
                send(Msg::Failed(format!("cannot read {}", p.display())));
                return;
            };
            let Ok(pdf) = hayro::hayro_syntax::Pdf::new(bytes) else {
                send(Msg::Failed("this PDF could not be read (encrypted or damaged)".into()));
                return;
            };
            let pages = pdf.pages();
            if pages.is_empty() {
                send(Msg::Failed("the PDF has no pages".into()));
                return;
            }
            if !send(Msg::Count(pages.len())) {
                return;
            }
            let cache = hayro::RenderCache::new();
            for i in 0..pages.len().min(MAX_PAGES) {
                let Some(img) = rasterize_page(&pages, i, RENDER_W, &cache) else { continue };
                let size = [img.width() as usize, img.height() as usize];
                let ci = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
                // the viewer was closed or moved on: stop rendering
                if !send(Msg::Page(i, ci)) {
                    return;
                }
            }
        });
        PdfDoc { path: path.to_path_buf(), rx, pages: vec![], total: 0, error: None }
    }

    fn take(&mut self, ctx: &egui::Context) {
        for m in self.rx.try_iter() {
            match m {
                Msg::Count(n) => {
                    self.total = n;
                    self.pages = vec![None; n.min(MAX_PAGES)];
                }
                Msg::Page(i, img) => {
                    if let Some(slot) = self.pages.get_mut(i) {
                        *slot = Some(ctx.load_texture(format!("pdf:{}:{i}", self.path.display()), img, egui::TextureOptions::LINEAR));
                    }
                }
                Msg::Failed(e) => self.error = Some(e),
            }
        }
    }

    /// The pages, one under the other, at `zoom` times the pane width.
    pub fn ui(&mut self, ui: &mut egui::Ui, zoom: f32) {
        self.take(ui.ctx());
        if let Some(e) = &self.error {
            crate::chrome::hint(ui, e);
            return;
        }
        let t = crate::chrome::tokens(ui);
        if self.total > MAX_PAGES {
            crate::chrome::hint(ui, &format!("Showing the first {MAX_PAGES} of {} pages; open the PDF for the rest.", self.total));
        }
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            let w = (ui.available_width() - 12.0).max(120.0) * zoom;
            if self.pages.is_empty() {
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(egui::RichText::new("Rendering the pages…").color(t.text_dim));
                });
            }
            for (i, page) in self.pages.iter().enumerate() {
                match page {
                    Some(tex) => {
                        let s = tex.size_vec2();
                        let size = egui::vec2(w, w * s.y / s.x.max(1.0));
                        let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        ui.painter().rect_filled(r.translate(egui::vec2(0.0, 2.0)), 2.0, Color32::from_black_alpha(28));
                        ui.painter().image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(w, w * 1.414), egui::Sense::hover());
                        ui.painter().rect_filled(r, 2.0, Color32::WHITE);
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, format!("page {}", i + 1), egui::FontId::proportional(13.0), Color32::GRAY);
                    }
                }
                ui.add_space(12.0);
            }
        });
    }
}

/// One page as RGBA pixels, `draw_w` pixels wide (Tigriden `viewer.rs`, rasterize_page).
fn rasterize_page<'a>(pages: &'a [hayro::hayro_syntax::page::Page<'a>], index: usize, draw_w: u32, cache: &hayro::RenderCache<'a>) -> Option<image::RgbaImage> {
    let page = pages.get(index)?;
    let (page_w, _) = page.render_dimensions();
    let scale = draw_w as f32 / page_w.max(1.0);
    // the width is stated outright: hayro sizes its pixmap as floor(page_w * scale), which
    // in f32 can come out one pixel short
    let settings = hayro::RenderSettings { x_scale: scale, y_scale: scale, width: Some(draw_w.min(u16::MAX as u32) as u16), height: None, bg_color: hayro::vello_cpu::color::palette::css::WHITE };
    let pixmap = hayro::render(page, cache, &hayro::hayro_interpret::InterpreterSettings::default(), &settings);
    image::RgbaImage::from_raw(pixmap.width() as u32, pixmap.height() as u32, pixmap.data_as_u8_slice().to_vec())
}

/// A CSV or TSV file as rows of cells (quoted fields with commas and doubled quotes).
pub fn parse_csv(text: &str, tab: bool) -> Vec<Vec<String>> {
    let sep = if tab { '\t' } else { ',' };
    let mut rows = vec![];
    let (mut row, mut cell, mut quoted) = (vec![], String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
        } else if c == sep {
            row.push(std::mem::take(&mut cell));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
            if rows.len() >= 5000 {
                return rows;
            }
        } else {
            cell.push(c);
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    #[test]
    fn csv_quotes_and_newlines() {
        let r = super::parse_csv("a,b\n\"x, y\",\"say \"\"hi\"\"\"\r\n3,4", false);
        assert_eq!(r, vec![vec!["a", "b"], vec!["x, y", "say \"hi\""], vec!["3", "4"]]);
    }
}
