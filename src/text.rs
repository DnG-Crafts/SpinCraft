//! Turns text into outline paths using a TrueType font.

use crate::geom;
use crate::model::{Path, P};

pub const BUILTIN: &str = "Built-in sans";

/// Lists fonts available on this computer (file stem, full path).
pub fn system_fonts() -> Vec<(String, String)> {
    let mut out = vec![(BUILTIN.to_string(), String::new())];
    let home = std::env::var("HOME").unwrap_or_default();
    let mut dirs: Vec<String> = vec![];
    if cfg!(windows) {
        dirs.push(std::env::var("WINDIR").map(|w| format!("{w}\\Fonts")).unwrap_or_else(|_| "C:\\Windows\\Fonts".into()));
        dirs.push(std::env::var("LOCALAPPDATA").map(|l| format!("{l}\\Microsoft\\Windows\\Fonts")).unwrap_or_default());
    } else if cfg!(target_os = "macos") {
        dirs.push("/System/Library/Fonts".into());
        dirs.push("/Library/Fonts".into());
        if !home.is_empty() {
            dirs.push(format!("{home}/Library/Fonts"));
        }
    } else {
        dirs.push("/usr/share/fonts".into());
        dirs.push("/usr/local/share/fonts".into());
        if !home.is_empty() {
            dirs.push(format!("{home}/.local/share/fonts"));
            dirs.push(format!("{home}/.fonts"));
        }
    }
    let mut found: Vec<(String, String)> = vec![];
    for d in dirs {
        if !d.is_empty() {
            collect_fonts(std::path::Path::new(&d), 0, &mut found);
        }
    }
    found.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    found.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    out.extend(found);
    out
}

/// Font files in a folder; Linux and macOS keep them in sub-folders, so look a few levels down.
fn collect_fonts(dir: &std::path::Path, depth: u32, out: &mut Vec<(String, String)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 4 {
                collect_fonts(&p, depth + 1, out);
            }
            continue;
        }
        let Some(ext) = p.extension().map(|x| x.to_string_lossy().to_lowercase()) else { continue };
        if ext == "ttf" || ext == "otf" {
            if let Some(stem) = p.file_stem() {
                out.push((stem.to_string_lossy().to_string(), p.to_string_lossy().to_string()));
            }
        }
    }
}

struct Builder {
    paths: Vec<Path>,
    cur: Vec<P>,
    scale: f64,
    ox: f64,
    oy: f64,
}

impl Builder {
    fn tp(&self, x: f32, y: f32) -> P {
        [self.ox + x as f64 * self.scale, self.oy + y as f64 * self.scale]
    }
    fn flush(&mut self) {
        if self.cur.len() > 2 {
            let mut pts = std::mem::take(&mut self.cur);
            if geom::dist(pts[0], *pts.last().unwrap()) < 1e-6 {
                pts.pop();
            }
            self.paths.push(Path { pts, closed: true });
        }
        self.cur.clear();
    }
}

impl ttf_parser::OutlineBuilder for Builder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flush();
        let p = self.tp(x, y);
        self.cur.push(p);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.tp(x, y);
        self.cur.push(p);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let p0 = *self.cur.last().unwrap_or(&[0.0, 0.0]);
        let p1 = self.tp(x1, y1);
        let p2 = self.tp(x, y);
        geom::quad(&mut self.cur, p0, p1, p2);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let p0 = *self.cur.last().unwrap_or(&[0.0, 0.0]);
        let (p1, p2, p3) = (self.tp(x1, y1), self.tp(x2, y2), self.tp(x, y));
        geom::cubic(&mut self.cur, p0, p1, p2, p3);
    }
    fn close(&mut self) {
        self.flush();
    }
}

/// Builds outlines for `text` with its baseline-left corner at `origin` and cap height ~`height` mm.
pub fn text_paths(text: &str, font_path: &str, height: f64, spacing: f64, origin: P) -> Result<Vec<Path>, String> {
    let data: Vec<u8> = if font_path.is_empty() {
        epaint_default_fonts::UBUNTU_LIGHT.to_vec()
    } else {
        std::fs::read(font_path).map_err(|e| format!("Could not read font: {e}"))?
    };
    let face = ttf_parser::Face::parse(&data, 0).map_err(|e| format!("Could not read font: {e}"))?;
    let cap = face.capital_height().map(|c| c as f64).unwrap_or(face.ascender() as f64 * 0.7).max(1.0);
    let scale = height / cap;
    let line_h = (face.ascender() - face.descender() + face.line_gap()) as f64 * scale;
    let mut b = Builder { paths: vec![], cur: vec![], scale, ox: origin[0], oy: origin[1] };
    for (li, line) in text.lines().enumerate() {
        b.ox = origin[0];
        b.oy = origin[1] - li as f64 * line_h;
        for ch in line.chars() {
            let Some(gid) = face.glyph_index(ch) else {
                b.ox += height * 0.5;
                continue;
            };
            face.outline_glyph(gid, &mut b);
            b.flush();
            let adv = face.glyph_hor_advance(gid).unwrap_or(0) as f64 * scale;
            b.ox += adv + spacing;
        }
    }
    Ok(b.paths)
}
