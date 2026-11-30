//! A design project: a folder with the chosen standards, the team, attachments and every
//! artifact the agents produce (calculations, drawings, reports, pictures).
//!
//! ```text
//! <project>/project.json        name, description, standards (library ids), team
//! <project>/attachments/        files the engineer dropped into the chat
//! <project>/calcs/<name>.json   calculation sheets (th_eng::calc::Sheet) + <name>.md
//! <project>/drawings/<name>.svg/.dxf/.json
//! <project>/reports/<name>.pdf/.md
//! <project>/images/             pictures returned by plugins
//! <project>/work/               scratch folder for Claude Code / Codex
//! <project>/chat.json           conversation of the coordinator + the transcript shown in the UI
//! ```

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{read_json, write_json};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProjectInfo {
    pub name: String,
    pub description: String,
    /// Library ids of the standards the engineer chose for this project.
    pub standards: Vec<String>,
    pub team: String,
    /// Free text the agents always see: client, site, units, office rules.
    pub notes: String,
    /// The plugins (MCP programs) this project uses; None = every enabled plugin.
    pub plugins: Option<Vec<String>>,
    /// Project mode: the bot (id) that manages the project; empty = not chosen yet.
    pub manager: String,
    /// Where the manager sits on the project diagram.
    pub manager_pos: [f32; 2],
    /// The teams and bots the manager hands work to, each with its assignment.
    pub members: Vec<ProjectMember>,
}

/// Who a project member is: one of the user's bots, or a saved team (through its lead).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemberKind {
    #[default]
    Bot,
    Team,
}

/// A team or bot on the project diagram, linked to the manager by its assignment.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct ProjectMember {
    pub kind: MemberKind,
    /// The bot's id, or the team's name.
    pub id: String,
    /// The assignment or job description: what this member does in the project.
    pub assignment: String,
    pub pos: [f32; 2],
}

impl ProjectInfo {
    /// Whether the project lets its agents use this plugin.
    pub fn allows_plugin(&self, name: &str) -> bool {
        self.plugins.as_ref().is_none_or(|l| l.iter().any(|p| p == name))
    }
}

impl Default for ProjectInfo {
    fn default() -> Self {
        ProjectInfo { name: "Untitled".into(), description: String::new(), standards: vec![], team: crate::config::default_team().name, notes: String::new(), plugins: None, manager: String::new(), manager_pos: [60.0, 200.0], members: vec![] }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum ArtifactKind {
    Calculation,
    Drawing,
    Report,
    Image,
    Attachment,
    Work,
}

impl ArtifactKind {
    pub fn folder(self) -> &'static str {
        match self {
            ArtifactKind::Calculation => "calcs",
            ArtifactKind::Drawing => "drawings",
            ArtifactKind::Report => "reports",
            ArtifactKind::Image => "images",
            ArtifactKind::Attachment => "attachments",
            ArtifactKind::Work => "work",
        }
    }
    pub fn all() -> [ArtifactKind; 6] {
        [ArtifactKind::Calculation, ArtifactKind::Drawing, ArtifactKind::Report, ArtifactKind::Image, ArtifactKind::Attachment, ArtifactKind::Work]
    }
    pub fn label(self) -> &'static str {
        match self {
            ArtifactKind::Calculation => "Calculations",
            ArtifactKind::Drawing => "Drawings",
            ArtifactKind::Report => "Reports",
            ArtifactKind::Image => "Pictures",
            ArtifactKind::Attachment => "Attachments",
            ArtifactKind::Work => "Work files",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Artifact {
    pub kind: ArtifactKind,
    /// Base name without extension (one artifact may have several files: .svg + .dxf).
    pub name: String,
    pub files: Vec<PathBuf>,
    pub modified: u64,
}

#[derive(Debug, Clone)]
pub struct Project {
    pub dir: PathBuf,
    pub info: ProjectInfo,
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().chars() {
        if c.is_alphanumeric() || c == '.' {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    // a leading dot would make a hidden folder (".", ".." and ".x" names); Windows drops a
    // trailing dot, so the file would not be found again under the name given
    let out: String = out.trim_start_matches(['.', '_']).trim_end_matches(['_', '.']).chars().take(80).collect();
    let out = out.trim_end_matches(['_', '.']).to_string();
    if out.is_empty() {
        "untitled".into()
    } else if reserved_on_windows(&out) {
        // CON, NUL, COM1 … are devices on Windows, also with an extension
        format!("{out}_")
    } else {
        out
    }
}

/// Windows' device names, which no file may have (with any extension): CON, PRN, AUX, NUL,
/// COM1-9, LPT1-9.
fn reserved_on_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit() && stem.as_bytes()[3] != b'0')
}

/// Why Windows cannot store a file or folder of this name, if it cannot: the characters
/// < > : " | ? * and control characters, a device name, or a trailing dot or space. A `:` in
/// particular would silently write an NTFS stream, a hidden part of another file.
pub fn windows_name_problem(name: &str) -> Option<String> {
    if let Some(c) = name.chars().find(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || c.is_control()) {
        return Some(format!("'{name}' holds '{}', which Windows does not allow in a file name", c.escape_default()));
    }
    if reserved_on_windows(name) {
        return Some(format!("'{name}' is a device name on Windows (CON, PRN, AUX, NUL, COM1-9, LPT1-9), so no file may be called that"));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some(format!("'{name}' ends with a dot or a space, which Windows drops from file names"));
    }
    None
}

impl Project {
    pub fn create(dir: &Path, info: ProjectInfo) -> Result<Project, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for k in ArtifactKind::all() {
            std::fs::create_dir_all(dir.join(k.folder())).map_err(|e| e.to_string())?;
        }
        // an absolute folder, so tools that run programs in a subfolder (run_python, Claude Code,
        // Codex) still find the project when it was opened by a relative path
        let p = Project { dir: std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()), info };
        p.save()?;
        Ok(p)
    }

    pub fn open(dir: &Path) -> Result<Project, String> {
        let info: ProjectInfo = read_json(&dir.join("project.json"))?;
        for k in ArtifactKind::all() {
            let _ = std::fs::create_dir_all(dir.join(k.folder()));
        }
        Ok(Project { dir: std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf()), info })
    }

    /// Opens the folder as a project, creating it if needed.
    pub fn open_or_create(dir: &Path) -> Result<Project, String> {
        if dir.join("project.json").is_file() {
            Project::open(dir)
        } else {
            let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".into());
            Project::create(dir, ProjectInfo { name, ..Default::default() })
        }
    }

    pub fn save(&self) -> Result<(), String> {
        write_json(&self.dir.join("project.json"), &self.info, false)
    }

    /// The projects in a folder (each subfolder with a project.json), newest change first.
    pub fn list_in(root: &Path) -> Vec<Project> {
        let mut out: Vec<(std::time::SystemTime, Project)> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join("project.json").is_file())
            .filter_map(|e| {
                let t = std::fs::metadata(e.path().join("project.json")).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                Project::open(&e.path()).ok().map(|p| (t, p))
            })
            .collect();
        out.sort_by(|a, b| b.0.cmp(&a.0));
        out.into_iter().map(|(_, p)| p).collect()
    }

    /// Moves the project folder to the Trash (macOS), the Recycle Bin (Windows) or the XDG
    /// trash (Linux), so a deleted project can be restored. Refuses a folder that is not a
    /// project.
    pub fn trash(dir: &Path) -> Result<(), String> {
        if !dir.join("project.json").is_file() {
            return Err(format!("{} is not a project folder", dir.display()));
        }
        trash_folder(dir)
    }

    /// The project's own conversation with its manager in project mode.
    pub const MANAGER_CHAT_KEY: &'static str = "project-manager";
    pub const MANAGER_CHAT_FILE: &'static str = "chat-project-manager.json";

    pub fn folder(&self, k: ArtifactKind) -> PathBuf {
        self.dir.join(k.folder())
    }

    /// A path inside the project; rejects absolute paths and `..` that leave it.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf, String> {
        let p = Path::new(rel.trim());
        // a relative name such as "a:b.txt" reads as drive A: on Windows, and joining it would
        // replace the project folder; name the real problem (the ':') instead of "outside"
        if cfg!(windows) && !p.is_absolute() {
            for seg in rel.trim().split(['/', '\\']).filter(|s| !s.is_empty() && *s != "." && *s != "..") {
                if let Some(why) = windows_name_problem(seg) {
                    return Err(format!("{why}: choose another name for '{rel}'"));
                }
            }
        }
        let joined = if p.is_absolute() { p.to_path_buf() } else { self.dir.join(p) };
        let mut norm = PathBuf::new();
        for c in joined.components() {
            match c {
                std::path::Component::ParentDir => {
                    norm.pop();
                }
                std::path::Component::CurDir => {}
                other => norm.push(other),
            }
        }
        if !norm.starts_with(&self.dir) {
            return Err(format!("'{rel}' is outside the project folder"));
        }
        if cfg!(windows) {
            if let Ok(inside) = norm.strip_prefix(&self.dir) {
                for c in inside.components() {
                    if let Some(why) = windows_name_problem(&c.as_os_str().to_string_lossy()) {
                        return Err(format!("{why}: choose another name for '{rel}'"));
                    }
                }
            }
        }
        Ok(norm)
    }

    pub fn artifacts(&self) -> Vec<Artifact> {
        let mut out: Vec<Artifact> = vec![];
        for k in ArtifactKind::all() {
            let Ok(rd) = std::fs::read_dir(self.folder(k)) else { continue };
            let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
            files.sort();
            for f in files {
                let name = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                if name.starts_with('.') || f.extension().is_some_and(|e| e == "tmp") {
                    continue;
                }
                // group by stem for calculations / drawings / reports; one per file otherwise
                let group = matches!(k, ArtifactKind::Calculation | ArtifactKind::Drawing | ArtifactKind::Report);
                let modified = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                if group {
                    if let Some(a) = out.iter_mut().find(|a| a.kind == k && a.name == name) {
                        a.files.push(f);
                        a.modified = a.modified.max(modified);
                        continue;
                    }
                    out.push(Artifact { kind: k, name, files: vec![f], modified });
                } else {
                    let name = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    out.push(Artifact { kind: k, name, files: vec![f], modified });
                }
            }
        }
        out
    }

    /// Copies a file into attachments/ and returns the new path.
    pub fn attach(&self, src: &Path) -> Result<PathBuf, String> {
        let name = src.file_name().ok_or("no file name")?.to_string_lossy().to_string();
        let mut dst = self.folder(ArtifactKind::Attachment).join(&name);
        if dst == src {
            return Ok(dst);
        }
        let mut n = 1;
        while dst.exists() {
            let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            dst = self.folder(ArtifactKind::Attachment).join(format!("{stem}_{n}{ext}"));
            n += 1;
        }
        std::fs::copy(src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        Ok(dst)
    }

    /// A path as the agents and the chat write it: relative to the project, with `/` also on
    /// Windows (which takes both), so links and paths read the same on every system.
    pub fn rel(&self, p: &Path) -> String {
        match p.strip_prefix(&self.dir) {
            Ok(r) if cfg!(windows) => r.display().to_string().replace('\\', "/"),
            Ok(r) => r.display().to_string(),
            Err(_) => p.display().to_string(),
        }
    }
}

/// Reads a file as text for an agent: PDF text, spreadsheet-like CSV, plain text.
pub fn read_text(p: &Path, max_chars: usize) -> Result<String, String> {
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let text = match ext.as_str() {
        "pdf" => {
            let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
            let t = pdf_extract::extract_text_from_mem(&bytes).map_err(|e| format!("PDF text extraction failed: {e}"))?;
            if t.trim().is_empty() {
                return Err("the PDF has no text layer (scanned?); use describe_image on page pictures instead".into());
            }
            t
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => return Err("this is an image; use describe_image to look at it".into()),
        _ => {
            let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            String::from_utf8_lossy(&bytes).to_string()
        }
    };
    Ok(clip(&text, max_chars))
}

pub fn clip(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars).collect();
        format!("{head}\n…[truncated: {} more characters]", s.chars().count() - max_chars)
    }
}

pub fn is_image(p: &Path) -> bool {
    matches!(p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).as_deref(), Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"))
}


#[cfg(target_os = "macos")]
fn trash_folder(dir: &Path) -> Result<(), String> {
    // the Finder moves it, so "Put Back" works
    let script = format!("tell application \"Finder\" to delete (POSIX file \"{}\" as alias)", dir.display().to_string().replace('\\', "\\\\").replace('"', "\\\""));
    // the first time macOS asks whether TellusHive may control the Finder; a request that is
    // not answered in 20 s falls back to moving the folder into ~/.Trash itself
    if let Ok(mut child) = std::process::Command::new("osascript").args(["-e", &script]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        let start = std::time::Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(st)) if st.success() && !dir.exists() => return Ok(()),
                Ok(Some(_)) => break,
                Ok(None) if start.elapsed() < std::time::Duration::from_secs(20) => std::thread::sleep(std::time::Duration::from_millis(100)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
    }
    // without Finder automation permission: ~/.Trash directly
    let trash = dirs::home_dir().unwrap_or_default().join(".Trash");
    let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "project".into());
    let mut to = trash.join(&name);
    let mut n = 2;
    while to.exists() {
        to = trash.join(format!("{name} {n}"));
        n += 1;
    }
    std::fs::rename(dir, &to).map_err(|e| format!("could not move {} to the Trash: {e}", dir.display()))
}

#[cfg(windows)]
fn trash_folder(dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let p = dir.display().to_string().replace('\'', "''");
    let cmd = format!("Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory('{p}', 'OnlyErrorDialogs', 'SendToRecycleBin')");
    let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &cmd]).creation_flags(0x0800_0000).output().map_err(|e| e.to_string())?;
    if out.status.success() && !dir.exists() {
        Ok(())
    } else {
        Err(format!("could not move {} to the Recycle Bin: {}", dir.display(), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn trash_folder(dir: &Path) -> Result<(), String> {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".local/share")).join("Trash");
    let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "project".into());
    std::fs::create_dir_all(base.join("files")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(base.join("info")).map_err(|e| e.to_string())?;
    let mut to = base.join("files").join(&name);
    let mut n = 2;
    while to.exists() {
        to = base.join("files").join(format!("{name}.{n}"));
        n += 1;
    }
    let info = format!("[Trash Info]\nPath={}\nDeletionDate=\n", dir.display());
    let _ = std::fs::write(base.join("info").join(format!("{}.trashinfo", to.file_name().unwrap_or_default().to_string_lossy())), info);
    std::fs::rename(dir, &to).map_err(|e| format!("could not move {} to the trash: {e}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_windows_can_store() {
        assert!(windows_name_problem("bad:name.txt").is_some(), "a colon writes an NTFS stream");
        assert!(windows_name_problem("what?.txt").is_some());
        assert!(windows_name_problem("CON.txt").is_some() && windows_name_problem("com1").is_some() && windows_name_problem("LPT9.log").is_some());
        assert!(windows_name_problem("report.").is_some() && windows_name_problem("report ").is_some());
        for ok in ["COM0.txt", "CONsole.txt", "รายงาน report 1.pdf", "a b (A&B).md", "beam_B1.json"] {
            assert!(windows_name_problem(ok).is_none(), "{ok}");
        }
        // names made by slug are always storable
        assert_eq!(slug("CON"), "CON_");
        assert_eq!(slug("nul"), "nul_");
        assert_eq!(slug("Beam v1."), "Beam_v1");
        assert_eq!(slug("คาน B1 beam"), "คาน_B1_beam");
    }

    #[test]
    fn resolve_stays_inside() {
        let d = std::env::temp_dir().join(format!("adproj_{}", std::process::id()));
        let p = Project::create(&d, ProjectInfo::default()).unwrap();
        assert!(p.resolve("calcs/a.json").is_ok());
        assert!(p.resolve("../x").is_err());
        assert!(p.resolve("/etc/passwd").is_err());
        if cfg!(windows) {
            // "a:b.txt" reads as drive A:; the reason given is the ':' (not "outside")
            let e = p.resolve("work/a:b.txt").unwrap_err();
            assert!(e.contains("':'") && !e.contains("outside"), "{e}");
            let e = p.resolve("a:b.txt").unwrap_err();
            assert!(e.contains("':'") && !e.contains("outside"), "{e}");
            assert!(p.resolve("work/CON.txt").unwrap_err().contains("device name"));
            assert!(p.resolve("work/../calcs/./ok.json").is_ok(), "dots are path steps, not names");
        }
        std::fs::write(p.folder(ArtifactKind::Drawing).join("beam.svg"), "<svg/>").unwrap();
        std::fs::write(p.folder(ArtifactKind::Drawing).join("beam.dxf"), "0\nEOF").unwrap();
        let a = p.artifacts();
        assert_eq!(a.iter().filter(|a| a.kind == ArtifactKind::Drawing).count(), 1);
        assert_eq!(a[0].files.len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}
