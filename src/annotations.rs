// ============================================================================
// annotations.rs — Annotation Model, Cairo Renderer, Hit-Testing & .okular ZIP Archive
// ============================================================================

use std::fs;
use std::path::Path;

use gtk::cairo::{Context, LineCap, LineJoin};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnnotTool {
    Highlight,
    Underline,
    PopupNote,
    InlineNote,
    Freehand,
    Line,
    Polygon,
    Ellipse,
    Stamp,
    Typewriter,
}

impl AnnotTool {
    pub const ALL: &'static [AnnotTool] = &[
        Self::Highlight,
        Self::Underline,
        Self::PopupNote,
        Self::InlineNote,
        Self::Freehand,
        Self::Line,
        Self::Polygon,
        Self::Ellipse,
        Self::Stamp,
        Self::Typewriter,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Highlight => "Highlight",
            Self::Underline => "Underline",
            Self::PopupNote => "Pop-up Note",
            Self::InlineNote => "Inline Note",
            Self::Freehand => "Freehand",
            Self::Line => "Line",
            Self::Polygon => "Polygon",
            Self::Ellipse => "Ellipse",
            Self::Stamp => "Stamp",
            Self::Typewriter => "Typewriter",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl AnnotColor {
    pub const YELLOW: Self = Self { r: 255, g: 230, b: 40, a: 110 };
    pub const BLACK: Self = Self { r: 30, g: 32, b: 36, a: 235 };
    pub const RED: Self = Self { r: 229, g: 57, b: 53, a: 210 };
    pub const BLUE: Self = Self { r: 30, g: 136, b: 229, a: 210 };
    pub const GREEN: Self = Self { r: 67, g: 160, b: 71, a: 210 };
    pub const ORANGE: Self = Self { r: 251, g: 140, b: 0, a: 210 };

    pub const PRESETS: &'static [(&'static str, Self)] = &[
        ("Yellow", Self::YELLOW),
        ("Red", Self::RED),
        ("Blue", Self::BLUE),
        ("Green", Self::GREEN),
        ("Orange", Self::ORANGE),
        ("Black", Self::BLACK),
    ];

    pub fn cairo_rgba(self, override_alpha: Option<f64>) -> (f64, f64, f64, f64) {
        (
            self.r as f64 / 255.0,
            self.g as f64 / 255.0,
            self.b as f64 / 255.0,
            override_alpha.unwrap_or_else(|| self.a as f64 / 255.0),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect2D {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect2D {
    pub fn normalized(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        Self {
            x: x0.min(x1),
            y: y0.min(y1),
            w: (x1 - x0).abs(),
            h: (y1 - y0).abs(),
        }
    }

    pub fn contains(self, px: f64, py: f64, pad: f64) -> bool {
        px >= self.x - pad
            && px <= self.x + self.w + pad
            && py >= self.y - pad
            && py <= self.y + self.h + pad
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AnnotGeometry {
    Quads(Vec<Rect2D>),
    Point { x: f64, y: f64 },
    Rect(Rect2D),
    Line { x1: f64, y1: f64, x2: f64, y2: f64 },
    Points(Vec<(f64, f64)>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: u64,
    pub page_index: usize,
    pub kind: AnnotTool,
    pub color: AnnotColor,
    pub stroke_width: f64,
    pub text: String,
    pub geometry: AnnotGeometry,
}

pub fn draw_annotations(
    cr: &Context,
    annots: &[Annotation],
    page_index: usize,
    page_x: f64,
    page_y: f64,
    zoom: f64,
) {
    for a in annots {
        if a.page_index != page_index {
            continue;
        }
        draw_single_annotation(cr, a, page_x, page_y, zoom);
    }
}

pub fn draw_single_annotation(cr: &Context, a: &Annotation, page_x: f64, page_y: f64, zoom: f64) {
    cr.save().ok();
    cr.set_line_cap(LineCap::Round);
    cr.set_line_join(LineJoin::Round);

    match (&a.kind, &a.geometry) {
        (AnnotTool::Highlight, AnnotGeometry::Quads(rects)) => {
            let (r, g, b, alpha) = a.color.cairo_rgba(Some(0.38));
            cr.set_source_rgba(r, g, b, alpha);
            for rect in rects {
                cr.rectangle(
                    page_x + rect.x * zoom,
                    page_y + rect.y * zoom,
                    rect.w * zoom,
                    rect.h * zoom,
                );
                let _ = cr.fill();
            }
        }
        (AnnotTool::Underline, AnnotGeometry::Quads(rects)) => {
            let (r, g, b, alpha) = a.color.cairo_rgba(Some(0.92));
            cr.set_source_rgba(r, g, b, alpha);
            cr.set_line_width((a.stroke_width * zoom).max(1.5));
            for rect in rects {
                let y = page_y + (rect.y + rect.h - 1.0) * zoom;
                cr.move_to(page_x + rect.x * zoom, y);
                cr.line_to(page_x + (rect.x + rect.w) * zoom, y);
                let _ = cr.stroke();
            }
        }
        (AnnotTool::PopupNote, AnnotGeometry::Point { x, y }) => {
            let sx = page_x + x * zoom;
            let sy = page_y + y * zoom;
            let s = (24.0 * zoom).clamp(18.0, 38.0);
            // Sticky note icon with fold + shadow
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.25);
            cr.rectangle(sx + 2.0, sy + 2.0, s, s);
            let _ = cr.fill();

            let (r, g, b, _) = a.color.cairo_rgba(Some(0.96));
            cr.set_source_rgba(r, g, b, 0.96);
            cr.rectangle(sx, sy, s, s);
            let _ = cr.fill();

            cr.set_source_rgba(0.2, 0.18, 0.1, 0.85);
            cr.set_line_width(1.3);
            cr.rectangle(sx, sy, s, s);
            cr.move_to(sx + s * 0.22, sy + s * 0.35);
            cr.line_to(sx + s * 0.78, sy + s * 0.35);
            cr.move_to(sx + s * 0.22, sy + s * 0.58);
            cr.line_to(sx + s * 0.78, sy + s * 0.58);
            cr.move_to(sx + s * 0.22, sy + s * 0.78);
            cr.line_to(sx + s * 0.58, sy + s * 0.78);
            let _ = cr.stroke();
        }
        (AnnotTool::InlineNote, AnnotGeometry::Rect(rect)) => {
            let rx = page_x + rect.x * zoom;
            let ry = page_y + rect.y * zoom;
            let rw = (rect.w * zoom).max(36.0);
            let rh = (rect.h * zoom).max(24.0);
            let (r, g, b, _) = a.color.cairo_rgba(Some(0.88));
            cr.set_source_rgba(r, g, b, 0.88);
            cr.rectangle(rx, ry, rw, rh);
            let _ = cr.fill();

            cr.set_source_rgba(0.12, 0.12, 0.14, 0.85);
            cr.set_line_width(1.5);
            cr.rectangle(rx, ry, rw, rh);
            let _ = cr.stroke();

            cr.set_font_size((12.5 * zoom).clamp(9.0, 24.0));
            let mut line_y = ry + (15.0 * zoom).clamp(11.0, 24.0);
            for line in a.text.lines() {
                if line_y > ry + rh - 4.0 {
                    break;
                }
                cr.move_to(rx + 6.0 * zoom, line_y);
                let _ = cr.show_text(line);
                line_y += (15.5 * zoom).clamp(12.0, 26.0);
            }
        }
        (AnnotTool::Freehand, AnnotGeometry::Points(pts)) => {
            if pts.len() >= 2 {
                let (r, g, b, alpha) = a.color.cairo_rgba(None);
                cr.set_source_rgba(r, g, b, alpha);
                cr.set_line_width((a.stroke_width * zoom).max(1.5));
                cr.move_to(page_x + pts[0].0 * zoom, page_y + pts[0].1 * zoom);
                for &(px, py) in &pts[1..] {
                    cr.line_to(page_x + px * zoom, page_y + py * zoom);
                }
                let _ = cr.stroke();
            }
        }
        (AnnotTool::Line, AnnotGeometry::Line { x1, y1, x2, y2 }) => {
            let (r, g, b, alpha) = a.color.cairo_rgba(None);
            cr.set_source_rgba(r, g, b, alpha);
            cr.set_line_width((a.stroke_width * zoom).max(1.8));
            cr.move_to(page_x + x1 * zoom, page_y + y1 * zoom);
            cr.line_to(page_x + x2 * zoom, page_y + y2 * zoom);
            let _ = cr.stroke();
        }
        (AnnotTool::Polygon, AnnotGeometry::Points(pts)) => {
            if pts.len() >= 2 {
                let (r, g, b, _) = a.color.cairo_rgba(None);
                cr.set_source_rgba(r, g, b, 0.20);
                cr.move_to(page_x + pts[0].0 * zoom, page_y + pts[0].1 * zoom);
                for &(px, py) in &pts[1..] {
                    cr.line_to(page_x + px * zoom, page_y + py * zoom);
                }
                if pts.len() >= 3 {
                    cr.close_path();
                    let _ = cr.fill_preserve();
                }
                cr.set_source_rgba(r, g, b, 0.92);
                cr.set_line_width((a.stroke_width * zoom).max(1.8));
                let _ = cr.stroke();
            }
        }
        (AnnotTool::Ellipse, AnnotGeometry::Rect(rect)) => {
            let rw = (rect.w * zoom).max(4.0);
            let rh = (rect.h * zoom).max(4.0);
            let cx = page_x + (rect.x + rect.w * 0.5) * zoom;
            let cy = page_y + (rect.y + rect.h * 0.5) * zoom;
            cr.save().ok();
            cr.translate(cx, cy);
            cr.scale(rw * 0.5, rh * 0.5);
            cr.arc(0.0, 0.0, 1.0, 0.0, std::f64::consts::TAU);
            cr.restore().ok();
            let (r, g, b, alpha) = a.color.cairo_rgba(None);
            cr.set_source_rgba(r, g, b, 0.14);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(r, g, b, alpha);
            cr.set_line_width((a.stroke_width * zoom).max(1.8));
            let _ = cr.stroke();
        }
        (AnnotTool::Stamp, AnnotGeometry::Point { x, y }) => {
            let sx = page_x + x * zoom;
            let sy = page_y + y * zoom;
            let label = if a.text.is_empty() { "APPROVED" } else { &a.text };
            let w = ((label.len() as f64 * 11.5 + 24.0) * zoom).max(74.0);
            let h = 30.0 * zoom;
            let (r, g, b, _) = a.color.cairo_rgba(Some(0.92));
            cr.translate(sx + w * 0.5, sy + h * 0.5);
            cr.rotate(-0.10);
            cr.set_source_rgba(r, g, b, 0.15);
            cr.rectangle(-w * 0.5, -h * 0.5, w, h);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(r, g, b, 0.92);
            cr.set_line_width((2.2 * zoom).max(1.5));
            let _ = cr.stroke();

            cr.set_font_size((14.0 * zoom).clamp(10.0, 26.0));
            if let Ok(ext) = cr.text_extents(label) {
                cr.move_to(-ext.width() * 0.5, ext.height() * 0.4);
            } else {
                cr.move_to(-w * 0.4, 5.0 * zoom);
            }
            let _ = cr.show_text(label);
        }
        (AnnotTool::Typewriter, AnnotGeometry::Point { x, y }) => {
            let (r, g, b, _) = a.color.cairo_rgba(Some(0.95));
            cr.set_source_rgba(r, g, b, 0.96);
            let fsize = (14.5 * zoom).clamp(10.0, 28.0);
            cr.set_font_size(fsize);
            let mut ty = page_y + y * zoom + fsize;
            for line in a.text.lines() {
                cr.move_to(page_x + x * zoom, ty);
                let _ = cr.show_text(line);
                ty += fsize * 1.28;
            }
        }
        _ => {}
    }

    cr.restore().ok();
}

/// Returns the topmost annotation ID on `page_index` at unscaled 96-DPI page point `(px, py)`.
pub fn hit_test_annotation(
    annots: &[Annotation],
    page_index: usize,
    px: f64,
    py: f64,
) -> Option<u64> {
    for a in annots.iter().rev() {
        if a.page_index != page_index {
            continue;
        }
        let hit = match (&a.kind, &a.geometry) {
            (_, AnnotGeometry::Quads(rects)) => rects.iter().any(|r| r.contains(px, py, 4.0)),
            (_, AnnotGeometry::Rect(r)) => r.contains(px, py, 6.0),
            (AnnotTool::PopupNote, AnnotGeometry::Point { x, y }) => {
                Rect2D { x: *x, y: *y, w: 26.0, h: 26.0 }.contains(px, py, 4.0)
            }
            (AnnotTool::Stamp, AnnotGeometry::Point { x, y }) => {
                let w = (a.text.len() as f64 * 11.5 + 24.0).max(74.0);
                Rect2D { x: *x, y: *y, w, h: 32.0 }.contains(px, py, 6.0)
            }
            (AnnotTool::Typewriter, AnnotGeometry::Point { x, y }) => {
                let w = (a.text.len() as f64 * 8.5).clamp(40.0, 260.0);
                let h = (a.text.lines().count().max(1) as f64) * 20.0;
                Rect2D { x: *x, y: *y, w, h }.contains(px, py, 6.0)
            }
            (_, AnnotGeometry::Line { x1, y1, x2, y2 }) => {
                dist_to_segment(px, py, *x1, *y1, *x2, *y2) <= 8.0
            }
            (_, AnnotGeometry::Points(pts)) => pts
                .windows(2)
                .any(|w| dist_to_segment(px, py, w[0].0, w[0].1, w[1].0, w[1].1) <= 8.0)
                || (a.kind == AnnotTool::Polygon
                    && pts.len() >= 3
                    && point_in_polygon(px, py, pts)),
            _ => false,
        };
        if hit {
            return Some(a.id);
        }
    }
    None
}

fn dist_to_segment(px: f64, py: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-6 {
        return ((px - x1).powi(2) + (py - y1).powi(2)).sqrt();
    }
    let t = (((px - x1) * dx + (py - y1) * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = x1 + t * dx;
    let proj_y = y1 + t * dy;
    ((px - proj_x).powi(2) + (py - proj_y).powi(2)).sqrt()
}

fn point_in_polygon(px: f64, py: f64, pts: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        let intersect =
            ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / ((yj - yi) + 1e-12) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

// ============================================================================
// Pure-Rust Standard ZIP Reader & Writer for `.okular` Document Archives
// ============================================================================

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Saves a standard `.okular` ZIP archive bundling the original document, `metadata.xml`,
/// and Studio Reader `annotations.json` without external ZIP crate dependencies.
pub fn save_okular_archive(
    out_path: &Path,
    doc_filename: &str,
    doc_bytes: &[u8],
    annots: &[Annotation],
) -> Result<(), String> {
    let clean_name = Path::new(doc_filename)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document.pdf");

    let metadata_xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <okularArchive>\n\
           <documentInfo>\n\
             <file name=\"{clean_name}\"/>\n\
             <generator>Studio Reader V3</generator>\n\
           </documentInfo>\n\
         </okularArchive>\n"
    );
    let annots_json = serde_json::to_vec_pretty(annots)
        .map_err(|e| format!("Failed to serialize annotations: {e}"))?;

    let entries: [(&str, &[u8]); 3] = [
        ("metadata.xml", metadata_xml.as_bytes()),
        ("annotations.json", &annots_json),
        (clean_name, doc_bytes),
    ];

    let zip_bytes = build_store_zip(&entries);
    fs::write(out_path, zip_bytes).map_err(|e| format!("Failed to write .okular archive: {e}"))
}

pub fn load_okular_archive(path: &Path) -> Result<(String, Vec<u8>, Vec<Annotation>), String> {
    let data = fs::read(path).map_err(|e| format!("Failed to read .okular archive: {e}"))?;
    let files = parse_store_zip(&data)?;

    let mut annots: Vec<Annotation> = Vec::new();
    let mut doc_name = String::new();
    let mut doc_bytes: Option<Vec<u8>> = None;

    for (name, content) in files {
        if name == "annotations.json" {
            if let Ok(parsed) = serde_json::from_slice::<Vec<Annotation>>(&content) {
                annots = parsed;
            }
        } else if name != "metadata.xml" && !name.ends_with('/') && !content.is_empty() {
            if doc_bytes.is_none() || name.to_ascii_lowercase().ends_with(".pdf") {
                doc_name = name;
                doc_bytes = Some(content);
            }
        }
    }

    let bytes = doc_bytes.ok_or_else(|| "No embedded document found inside .okular archive".to_string())?;
    Ok((doc_name, bytes, annots))
}

fn build_store_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    struct CentralDirRec {
        name: Vec<u8>,
        crc: u32,
        size: u32,
        local_offset: u32,
    }
    let mut central = Vec::with_capacity(entries.len());

    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let size = data.len() as u32;
        let offset = out.len() as u32;

        // Local file header (30 bytes + name)
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 filename flag
        out.extend_from_slice(&0u16.to_le_bytes()); // method 0 = STORE
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes()); // compressed
        out.extend_from_slice(&size.to_le_bytes()); // uncompressed
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.push(CentralDirRec {
            name: name_bytes.to_vec(),
            crc,
            size,
            local_offset: offset,
        });
    }

    let cd_offset = out.len() as u32;
    for rec in &central {
        out.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version made by
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        out.extend_from_slice(&0u16.to_le_bytes()); // STORE
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&rec.crc.to_le_bytes());
        out.extend_from_slice(&rec.size.to_le_bytes());
        out.extend_from_slice(&rec.size.to_le_bytes());
        out.extend_from_slice(&(rec.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&rec.local_offset.to_le_bytes());
        out.extend_from_slice(&rec.name);
    }
    let cd_size = (out.len() as u32) - cd_offset;

    // End of central directory (22 bytes)
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(central.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn parse_store_zip(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    // Locate EOCD scanning backwards from end
    let mut eocd = None;
    let min_off = data.len().saturating_sub(65_557);
    if data.len() >= 22 {
        for i in (min_off..=data.len() - 22).rev() {
            if read_u32_le(data, i) == Some(0x0605_4B50) {
                eocd = Some(i);
                break;
            }
        }
    }
    let eocd_off = eocd.ok_or_else(|| "Invalid .okular ZIP archive (missing EOCD)".to_string())?;
    let cd_count = read_u16_le(data, eocd_off + 10).unwrap_or(0) as usize;
    let mut cd_off = read_u32_le(data, eocd_off + 16).unwrap_or(0) as usize;

    let mut out = Vec::with_capacity(cd_count);
    for _ in 0..cd_count {
        if read_u32_le(data, cd_off) != Some(0x0201_4B50) {
            break;
        }
        let method = read_u16_le(data, cd_off + 10).unwrap_or(99);
        let size = read_u32_le(data, cd_off + 24).unwrap_or(0) as usize;
        let name_len = read_u16_le(data, cd_off + 28).unwrap_or(0) as usize;
        let extra_len = read_u16_le(data, cd_off + 30).unwrap_or(0) as usize;
        let cmt_len = read_u16_le(data, cd_off + 32).unwrap_or(0) as usize;
        let loc_off = read_u32_le(data, cd_off + 42).unwrap_or(0) as usize;

        let name = data
            .get(cd_off + 46..cd_off + 46 + name_len)
            .map(|s| String::from_utf8_lossy(s).to_string())
            .unwrap_or_default();

        if method == 0 && read_u32_le(data, loc_off) == Some(0x0403_4B50) {
            let ln = read_u16_le(data, loc_off + 26).unwrap_or(0) as usize;
            let le = read_u16_le(data, loc_off + 28).unwrap_or(0) as usize;
            let payload_start = loc_off + 30 + ln + le;
            if let Some(payload) = data.get(payload_start..payload_start + size) {
                out.push((name, payload.to_vec()));
            }
        }
        cd_off += 46 + name_len + extra_len + cmt_len;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crc32_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn test_okular_archive_roundtrip() {
        let tmp = std::env::temp_dir().join("studio_reader_test.okular");
        let fake_pdf = b"%PDF-1.4\n%fake payload\n%%EOF\n";
        let annots = vec![
            Annotation {
                id: 1,
                page_index: 0,
                kind: AnnotTool::Highlight,
                color: AnnotColor::YELLOW,
                stroke_width: 2.0,
                text: String::new(),
                geometry: AnnotGeometry::Quads(vec![Rect2D { x: 10.0, y: 20.0, w: 80.0, h: 14.0 }]),
            },
            Annotation {
                id: 2,
                page_index: 1,
                kind: AnnotTool::PopupNote,
                color: AnnotColor::ORANGE,
                stroke_width: 2.0,
                text: "הערה בעברית!".to_string(),
                geometry: AnnotGeometry::Point { x: 42.5, y: 88.0 },
            },
        ];
        save_okular_archive(&tmp, "תרגול.pdf", fake_pdf, &annots).unwrap();
        let (name, bytes, loaded) = load_okular_archive(&tmp).unwrap();
        let _ = fs::remove_file(&tmp);

        assert_eq!(name, "תרגול.pdf");
        assert_eq!(bytes, fake_pdf);
        assert_eq!(loaded, annots);
    }

    #[test]
    fn test_hit_test_annotation() {
        let annots = vec![
            Annotation {
                id: 10,
                page_index: 0,
                kind: AnnotTool::InlineNote,
                color: AnnotColor::YELLOW,
                stroke_width: 2.0,
                text: "Note".into(),
                geometry: AnnotGeometry::Rect(Rect2D { x: 50.0, y: 50.0, w: 100.0, h: 60.0 }),
            },
            Annotation {
                id: 11,
                page_index: 0,
                kind: AnnotTool::PopupNote,
                color: AnnotColor::RED,
                stroke_width: 2.0,
                text: "Top".into(),
                geometry: AnnotGeometry::Point { x: 60.0, y: 60.0 },
            },
        ];
        assert_eq!(hit_test_annotation(&annots, 0, 65.0, 65.0), Some(11));
        assert_eq!(hit_test_annotation(&annots, 0, 120.0, 90.0), Some(10));
        assert_eq!(hit_test_annotation(&annots, 0, 5.0, 5.0), None);
    }
}
