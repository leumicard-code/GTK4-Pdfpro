// ============================================================================
// main.rs — Studio Document Reader V3.0 (Pure Rust + GTK 4 + Google PDFium)
//   • Okular-Class Pro Tools: Browse, Zoom Box, Area Selection, Text Selection,
//     Table Selection (Row/Col Split & Merge), 10x Magnifier Lens, 10-Type Annotations
//   • Draggable Resizable Paned Sidebar (Files / Outline + User Bookmarks)
//   • Direct Save to PDF (`FPDF_SaveAsCopy`) & `.okular` Document Archives
//   • 24 Studio Themes + Night/Sepia Paper Filters + Crisp Cairo Vector UI
// ============================================================================

mod annotations;
mod config;
mod icons;
mod pdfium;
mod themes;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use gtk::cairo::{self, Context, Filter, Format, ImageSurface};
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use gtk::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, DrawingArea,
    DropTarget, DropDown, Entry, EventControllerKey, EventControllerMotion,
    EventControllerScroll, EventControllerScrollFlags, FileDialog, FileFilter, GestureClick,
    GestureDrag, Label, ListBox, Notebook, Orientation, Paned, PolicyType, Popover,
    PropagationPhase, Revealer, ScrolledWindow, SelectionMode, Separator, TextBuffer, TextTag,
    TextView, UriLauncher, WrapMode,
};

use crate::annotations::{
    draw_annotations, draw_single_annotation, hit_test_annotation, load_okular_archive,
    save_okular_archive, AnnotColor, AnnotGeometry, AnnotTool, Annotation, Rect2D,
};
use crate::config::ReaderConfig;
use crate::icons::{CairoIcon, IconKind};
use crate::pdfium::{
    PaperMode, PdfBookmark, PdfDocument, PdfLinkTarget, PdfSearchHit, PdfSearchRect,
};
use crate::themes::{ALL_THEMES, StudioTheme};

const APP_ID: &str = "io.github.shaykadosh.StudioReaderV2";
const PAGE_GAP: f64 = 18.0;
const PAGE_PAD: f64 = 20.0;
const STAMP_PRESETS: &[&str] = &[
    "APPROVED",
    "DRAFT",
    "CONFIDENTIAL",
    "REVIEWED",
    "FINAL",
    "IMPORTANT",
];
const SUPPORTED_EXTS: &[&str] = &[
    "pdf", "okular", "md", "markdown", "txt", "rs", "toml", "json", "yml", "yaml", "py", "dart",
    "c", "h", "cpp", "sh", "log", "xml", "html", "css",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarTab {
    Files,
    Outline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolMode {
    Browse,
    Zoom,
    AreaSelect,
    TextSelect,
    TableSelect,
    Magnifier,
}

impl ToolMode {
    fn label(self) -> &'static str {
        match self {
            Self::Browse => "Browse",
            Self::Zoom => "Zoom",
            Self::AreaSelect => "Area",
            Self::TextSelect => "Text",
            Self::TableSelect => "Table",
            Self::Magnifier => "Magnifier",
        }
    }
}

#[derive(Clone)]
struct ToolbarButton {
    btn: Button,
    icon: CairoIcon,
    label: Label,
}

impl ToolbarButton {
    fn new(kind: IconKind, text: &str, tooltip: &str, theme: &StudioTheme) -> Self {
        let vbox = GtkBox::new(Orientation::Vertical, 2);
        vbox.set_halign(Align::Center);
        let icon = CairoIcon::new(kind, 18, theme.text);
        let label = Label::new(Some(text));
        label.add_css_class("tool-lbl");
        vbox.append(&icon.area);
        vbox.append(&label);

        let btn = Button::builder()
            .child(&vbox)
            .tooltip_text(tooltip)
            .build();
        btn.add_css_class("studio-tool-btn");
        Self { btn, icon, label }
    }

    fn set_active(&self, active: bool, theme: &StudioTheme) {
        self.btn.remove_css_class("studio-tool-btn");
        self.btn.remove_css_class("studio-tool-btn-active");
        self.btn.add_css_class(if active {
            "studio-tool-btn-active"
        } else {
            "studio-tool-btn"
        });

        self.label.remove_css_class("tool-lbl");
        self.label.remove_css_class("tool-lbl-active");
        self.label.add_css_class(if active {
            "tool-lbl-active"
        } else {
            "tool-lbl"
        });
        self.icon
            .set_color(if active { theme.accent } else { theme.text });
    }
}

struct TableBox {
    page_index: usize,
    rect: Rect2D,
    row_ys: Vec<f64>,
    col_xs: Vec<f64>,
}

struct PdfTabData {
    doc: Rc<PdfDocument>,
    current_page: usize,
    total_pages: usize,
    page_areas: Vec<DrawingArea>,
    scroll: ScrolledWindow,
    bookmarks: Vec<PdfBookmark>,
    user_bookmarks: Vec<(String, usize)>,
    /// LRU cache keyed by (page_idx, zoom_milli, paper_mode_u8)
    cache: HashMap<(usize, i32, u8), ImageSurface>,
    cache_order: Vec<(usize, i32, u8)>,
    search_hits: Vec<PdfSearchHit>,
    active_hit: Option<usize>,
    /// Precomputed Y offsets in Continuous Scroll mode (updated outside draw_func!)
    page_y_offsets: Vec<f64>,
    // Pro Tools & Annotations State
    annotations: Vec<Annotation>,
    dirty: bool,
    is_okular_archive: bool,
    archive_doc_name: String,
    zoom_history: Vec<(f64, f64, f64)>,
    drag_start: Option<(usize, f64, f64)>,
    drag_end: Option<(usize, f64, f64)>,
    browse_pan_origin: Option<(f64, f64)>,
    browse_drag_moved: bool,
    text_sel: Option<(usize, String, Vec<PdfSearchRect>)>,
    table_box: Option<TableBox>,
    magnifier_pos: Option<(usize, f64, f64)>,
    freehand_pts: Vec<(usize, f64, f64)>,
    polygon_pts: (Option<usize>, Vec<(f64, f64)>),
    hover_pt: Option<(usize, f64, f64)>,
}

impl PdfTabData {
    fn queue_draw_all(&self) {
        for area in &self.page_areas {
            if area.is_visible() {
                area.queue_draw();
            }
        }
    }

    fn clear_temp_overlays(&mut self) {
        self.drag_start = None;
        self.drag_end = None;
        self.text_sel = None;
        self.table_box = None;
        self.magnifier_pos = None;
        self.freehand_pts.clear();
        self.polygon_pts = (None, Vec::new());
    }
}

struct TextTabData {
    is_markdown: bool,
    raw_text: String,
    buffer: TextBuffer,
    view: TextView,
    /// (char_offset_in_buffer, heading_display_title)
    headings: Vec<(i32, String)>,
    /// (char_start, char_end)
    search_matches: Vec<(i32, i32)>,
    active_match: Option<usize>,
}

enum DocContent {
    Pdf(PdfTabData),
    Text(TextTabData),
}

struct ReaderTab {
    id: u64,
    path: PathBuf,
    stem: String,
    zoom: f64,
    content: DocContent,
}

#[derive(Clone)]
enum SidebarAction {
    OpenFile(PathBuf),
    JumpPdfPage(usize),
    JumpTextOffset(i32),
}

struct AppState {
    cfg: ReaderConfig,
    next_tab_id: u64,
    next_annot_id: u64,
    sidebar_tab: SidebarTab,
    tool_mode: ToolMode,
    annot_bar_open: bool,
    annot_drawing_active: bool,
    annot_tool: AnnotTool,
    annot_color: AnnotColor,
    stamp_label: String,
    tabs: Vec<ReaderTab>,
    welcome_present: bool,
    sidebar_actions: Vec<SidebarAction>,
    current_folder: Option<PathBuf>,
    suppress_scroll_sync: bool,

    css_provider: CssProvider,
    window: ApplicationWindow,
    notebook: Notebook,
    body_paned: Paned,
    sidebar_box: GtkBox,
    sidebar_list: ListBox,
    btn_tab_files: Button,
    btn_tab_outline: Button,
    search_revealer: Revealer,
    search_entry: Entry,
    search_count_lbl: Label,
    annot_revealer: Revealer,
    annot_tool_btns: Vec<(AnnotTool, Button)>,
    swatch_btns: Vec<(AnnotColor, Button)>,
    stamp_dropdown: DropDown,
    page_entry: Entry,
    page_total_lbl: Label,
    zoom_btn: Button,
    status_left: Label,
    status_mode_pill: Label,
    status_theme_pill: Label,
    status_zoom_pill: Label,

    // Themed toolbar icons
    tb_open: ToolbarButton,
    tb_prev: ToolbarButton,
    tb_next: ToolbarButton,
    tb_find: ToolbarButton,
    tb_zoom_out: ToolbarButton,
    tb_zoom_in: ToolbarButton,
    tb_scroll: ToolbarButton,
    tb_sidebar: ToolbarButton,
    tb_paper: ToolbarButton,
    tb_theme: ToolbarButton,
    tb_browse: ToolbarButton,
    tb_zoom_box: ToolbarButton,
    tb_area: ToolbarButton,
    tb_text_sel: ToolbarButton,
    tb_table_sel: ToolbarButton,
    tb_magnifier: ToolbarButton,
    tb_annotate: ToolbarButton,
    ico_search_bar: CairoIcon,
}

impl AppState {
    fn theme(&self) -> &'static StudioTheme {
        StudioTheme::by_index(self.cfg.theme_idx)
    }

    fn active_tab_vec_idx(&self) -> Option<usize> {
        if self.welcome_present || self.tabs.is_empty() {
            return None;
        }
        let page = self.notebook.current_page()? as usize;
        (page < self.tabs.len()).then_some(page)
    }

    fn tab_vec_idx_by_id(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }
}

fn is_supported_doc(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| SUPPORTED_EXTS.contains(&s.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn paper_mode_key(m: PaperMode) -> u8 {
    match m {
        PaperMode::Original => 0,
        PaperMode::Night => 1,
        PaperMode::Sepia => 2,
    }
}

fn recompute_pdf_layout(pdf: &mut PdfTabData, zoom: f64, continuous: bool) {
    pdf.page_y_offsets.clear();
    let mut y = PAGE_PAD;
    for (i, area) in pdf.page_areas.iter().enumerate() {
        let (pw, ph) = pdf.doc.page_size(i);
        let sw = (pw * zoom).round().max(120.0) as i32;
        let sh = (ph * zoom).round().max(120.0) as i32;
        // Small per-page DrawingArea -> NEVER hits GTK 4's 8192px GPU texture ceiling!
        area.set_content_width(sw + 10);
        area.set_content_height(sh + 10);
        area.set_visible(continuous || i == pdf.current_page);
        pdf.page_y_offsets.push(y);
        y += (sh as f64 + 10.0) + PAGE_GAP;
    }
}

fn apply_theme_to_ui(s: &AppState) {
    let th = s.theme();
    s.css_provider.load_from_string(&th.to_gtk_css());

    s.tb_open.set_active(false, th);
    s.tb_prev.set_active(false, th);
    s.tb_next.set_active(false, th);
    s.tb_find.set_active(s.search_revealer.reveals_child(), th);
    s.tb_zoom_out.set_active(false, th);
    s.tb_zoom_in.set_active(false, th);
    s.tb_scroll.set_active(s.cfg.continuous_scroll, th);
    s.tb_scroll.label.set_text(if s.cfg.continuous_scroll {
        "Scroll"
    } else {
        "Single"
    });
    s.tb_sidebar.set_active(s.cfg.show_sidebar, th);
    s.tb_paper
        .set_active(s.cfg.paper_mode != PaperMode::Original, th);
    s.tb_paper.label.set_text(s.cfg.paper_mode.short_label());
    s.tb_theme.set_active(false, th);

    let tool_active = |m: ToolMode| !s.annot_drawing_active && s.tool_mode == m;
    s.tb_browse.set_active(tool_active(ToolMode::Browse), th);
    s.tb_zoom_box.set_active(tool_active(ToolMode::Zoom), th);
    s.tb_area.set_active(tool_active(ToolMode::AreaSelect), th);
    s.tb_text_sel
        .set_active(tool_active(ToolMode::TextSelect), th);
    s.tb_table_sel
        .set_active(tool_active(ToolMode::TableSelect), th);
    s.tb_magnifier
        .set_active(tool_active(ToolMode::Magnifier), th);
    s.tb_annotate.set_active(s.annot_bar_open, th);

    for (tool, btn) in &s.annot_tool_btns {
        btn.remove_css_class("annot-btn");
        btn.remove_css_class("annot-btn-active");
        btn.add_css_class(if s.annot_drawing_active && *tool == s.annot_tool {
            "annot-btn-active"
        } else {
            "annot-btn"
        });
    }

    for (c, btn) in &s.swatch_btns {
        btn.remove_css_class("color-swatch");
        btn.remove_css_class("color-swatch-active");
        btn.add_css_class(if *c == s.annot_color {
            "color-swatch-active"
        } else {
            "color-swatch"
        });
    }
    s.stamp_dropdown
        .set_sensitive(s.annot_drawing_active && s.annot_tool == AnnotTool::Stamp);

    s.ico_search_bar.set_color(th.muted_rgb());
    s.status_theme_pill.set_text(th.name);

    let cursor_name = active_cursor_name(s);
    // Trigger repaint & cursor update on open PDF canvases
    for tab in &s.tabs {
        if let DocContent::Pdf(pdf) = &tab.content {
            for area in &pdf.page_areas {
                area.set_cursor_from_name(Some(cursor_name));
            }
            pdf.queue_draw_all();
        }
    }
}

fn active_cursor_name(s: &AppState) -> &'static str {
    if s.annot_drawing_active {
        match s.annot_tool {
            AnnotTool::Highlight | AnnotTool::Underline | AnnotTool::Typewriter => "text",
            _ => "crosshair",
        }
    } else {
        match s.tool_mode {
            ToolMode::Browse => "grab",
            ToolMode::Zoom => "zoom-in",
            ToolMode::AreaSelect => "crosshair",
            ToolMode::TextSelect => "text",
            ToolMode::TableSelect => "cell",
            ToolMode::Magnifier => "zoom-in",
        }
    }
}

fn rebuild_sidebar(state: &Rc<RefCell<AppState>>) {
    let mut s = state.borrow_mut();

    // Update sidebar tab pills
    let files_active = s.sidebar_tab == SidebarTab::Files;
    s.btn_tab_files.remove_css_class("sidebar-tab-btn");
    s.btn_tab_files.remove_css_class("sidebar-tab-btn-active");
    s.btn_tab_files.add_css_class(if files_active {
        "sidebar-tab-btn-active"
    } else {
        "sidebar-tab-btn"
    });
    s.btn_tab_outline.remove_css_class("sidebar-tab-btn");
    s.btn_tab_outline.remove_css_class("sidebar-tab-btn-active");
    s.btn_tab_outline.add_css_class(if !files_active {
        "sidebar-tab-btn-active"
    } else {
        "sidebar-tab-btn"
    });

    while let Some(child) = s.sidebar_list.first_child() {
        s.sidebar_list.remove(&child);
    }
    s.sidebar_actions.clear();

    let th = s.theme();
    let active_idx = s.active_tab_vec_idx();

    match s.sidebar_tab {
        SidebarTab::Files => {
            let mut entries: Vec<PathBuf> = Vec::new();
            if let Some(ref folder) = s.current_folder {
                if let Ok(rd) = fs::read_dir(folder) {
                    let mut folder_files: Vec<PathBuf> = rd
                        .filter_map(Result::ok)
                        .map(|e| e.path())
                        .filter(|p| p.is_file() && is_supported_doc(p))
                        .collect();
                    folder_files.sort();
                    entries.extend(folder_files);
                }
            }
            for rec in &s.cfg.recent_files {
                if rec.exists() && !entries.contains(rec) {
                    entries.push(rec.clone());
                }
            }

            if entries.is_empty() {
                let lbl = Label::new(Some("Open a file or folder (Ctrl+O)"));
                lbl.add_css_class("muted-lbl");
                lbl.set_margin_top(16);
                lbl.set_margin_bottom(16);
                s.sidebar_list.append(&lbl);
                return;
            }

            let current_open_path = active_idx.map(|i| s.tabs[i].path.clone());
            let mut selected_row_idx: Option<i32> = None;

            for (idx, p) in entries.into_iter().enumerate() {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let icon_kind = if ext == "pdf" || ext == "okular" {
                    IconKind::PdfBadge
                } else if ext == "md" || ext == "markdown" {
                    IconKind::MdBadge
                } else {
                    IconKind::TxtBadge
                };

                let row_box = GtkBox::new(Orientation::Horizontal, 8);
                row_box.set_direction(gtk::TextDirection::Ltr);
                let ico = CairoIcon::new(icon_kind, 15, th.accent);
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Document");
                let lbl = Label::new(Some(name));
                lbl.set_xalign(0.0);
                lbl.set_hexpand(true);
                lbl.set_ellipsize(pango::EllipsizeMode::End);
                row_box.append(&ico.area);
                row_box.append(&lbl);

                if current_open_path.as_ref() == Some(&p) {
                    selected_row_idx = Some(idx as i32);
                }

                s.sidebar_actions.push(SidebarAction::OpenFile(p));
                s.sidebar_list.append(&row_box);
            }

            if let Some(r_idx) = selected_row_idx {
                if let Some(row) = s.sidebar_list.row_at_index(r_idx) {
                    s.sidebar_list.select_row(Some(&row));
                }
            }
        }
        SidebarTab::Outline => {
            let Some(t_idx) = active_idx else {
                let lbl = Label::new(Some("No document open"));
                lbl.add_css_class("muted-lbl");
                lbl.set_margin_top(16);
                s.sidebar_list.append(&lbl);
                return;
            };

            let items: Vec<(String, SidebarAction, bool)> = match &s.tabs[t_idx].content {
                DocContent::Pdf(pdf) => {
                    let mut list = Vec::new();
                    for (bm_title, bm_page) in &pdf.user_bookmarks {
                        list.push((
                            format!("★ {bm_title}  (p.{})", bm_page + 1),
                            SidebarAction::JumpPdfPage(*bm_page),
                            *bm_page == pdf.current_page,
                        ));
                    }
                    if !pdf.bookmarks.is_empty() {
                        for bm in &pdf.bookmarks {
                            let indent = "  ".repeat(bm.depth.min(3));
                            list.push((
                                format!("{indent}{}  (p.{})", bm.title, bm.page_index + 1),
                                SidebarAction::JumpPdfPage(bm.page_index),
                                bm.page_index == pdf.current_page,
                            ));
                        }
                    } else if list.is_empty() {
                        for p in 0..pdf.total_pages {
                            list.push((
                                format!("Page {}", p + 1),
                                SidebarAction::JumpPdfPage(p),
                                p == pdf.current_page,
                            ));
                        }
                    }
                    list
                }
                DocContent::Text(txt) => txt
                    .headings
                    .iter()
                    .map(|(off, title)| (title.clone(), SidebarAction::JumpTextOffset(*off), false))
                    .collect(),
            };

            if items.is_empty() {
                let lbl = Label::new(Some("No headings found"));
                lbl.add_css_class("muted-lbl");
                lbl.set_margin_top(16);
                s.sidebar_list.append(&lbl);
                return;
            }

            let mut selected_row_idx: Option<i32> = None;
            for (i, (label_text, action, is_sel)) in items.into_iter().enumerate() {
                let lbl = Label::new(Some(&label_text));
                lbl.set_xalign(0.0);
                lbl.set_ellipsize(pango::EllipsizeMode::End);
                lbl.set_margin_top(2);
                lbl.set_margin_bottom(2);
                lbl.set_margin_start(4);
                s.sidebar_actions.push(action);
                s.sidebar_list.append(&lbl);
                if is_sel && selected_row_idx.is_none() {
                    selected_row_idx = Some(i as i32);
                }
            }
            if let Some(r_idx) = selected_row_idx {
                if let Some(row) = s.sidebar_list.row_at_index(r_idx) {
                    s.sidebar_list.select_row(Some(&row));
                }
            }
        }
    }
}

fn sync_header_and_status(state: &Rc<RefCell<AppState>>) {
    let s = state.borrow();
    let th = s.theme();
    s.status_theme_pill.set_text(th.name);

    let Some(idx) = s.active_tab_vec_idx() else {
        s.window
            .set_title(Some("Studio Reader V3 — PDF, Okular, Markdown & Text"));
        s.page_entry.set_text("—");
        s.page_total_lbl.set_text("/ —");
        s.zoom_btn.set_label("100%");
        s.status_left
            .set_text("Ready — Open a PDF, .okular archive, Markdown (.md), or Text (.txt) file");
        s.status_mode_pill.set_text("Studio Reader V3");
        s.status_zoom_pill.set_text("100%");
        s.search_count_lbl.set_text("");
        return;
    };

    let tab = &s.tabs[idx];
    let dirty_mark = match &tab.content {
        DocContent::Pdf(pdf) if pdf.dirty => " *",
        _ => "",
    };
    s.window
        .set_title(Some(&format!("{}{} — Studio Reader V3", tab.stem, dirty_mark)));
    let zoom_pct = (tab.zoom * 100.0).round() as i32;
    s.zoom_btn.set_label(&format!("{zoom_pct}%"));
    s.status_zoom_pill.set_text(&format!("{zoom_pct}%"));
    s.status_left.set_text(&tab.path.display().to_string());

    let tool_label = if s.annot_drawing_active {
        s.annot_tool.label()
    } else {
        s.tool_mode.label()
    };

    match &tab.content {
        DocContent::Pdf(pdf) => {
            s.page_entry.set_text(&format!("{}", pdf.current_page + 1));
            s.page_total_lbl.set_text(&format!("/ {}", pdf.total_pages));
            let fmt = if pdf.is_okular_archive { "OKULAR" } else { "PDF" };
            let annot_txt = if pdf.annotations.is_empty() {
                String::new()
            } else {
                format!(" • {} annots", pdf.annotations.len())
            };
            s.status_mode_pill.set_text(&format!(
                "Page {} / {} • {fmt} ({}) • {tool_label}{annot_txt}",
                pdf.current_page + 1,
                pdf.total_pages,
                s.cfg.paper_mode.short_label(),
            ));
            s.status_mode_pill
                .set_tooltip_text(Some(s.cfg.paper_mode.full_label()));
            if pdf.search_hits.is_empty() {
                if s.search_entry.text().trim().is_empty() {
                    s.search_count_lbl.set_text("");
                } else {
                    s.search_count_lbl.set_text("0 matches");
                }
            } else {
                let cur = pdf.active_hit.map(|i| i + 1).unwrap_or(1);
                s.search_count_lbl
                    .set_text(&format!("{cur} / {}", pdf.search_hits.len()));
            }
        }
        DocContent::Text(txt) => {
            let lines = txt.raw_text.lines().count().max(1);
            s.page_entry.set_text("1");
            s.page_total_lbl.set_text("/ 1");
            let kind = if txt.is_markdown { "Markdown" } else { "Text" };
            s.status_mode_pill
                .set_text(&format!("{lines} lines • {kind}"));
            if txt.search_matches.is_empty() {
                if s.search_entry.text().trim().is_empty() {
                    s.search_count_lbl.set_text("");
                } else {
                    s.search_count_lbl.set_text("0 matches");
                }
            } else {
                let cur = txt.active_match.map(|i| i + 1).unwrap_or(1);
                s.search_count_lbl
                    .set_text(&format!("{cur} / {}", txt.search_matches.len()));
            }
        }
    }
}

fn page_layout_metrics(pdf: &PdfTabData, page_idx: usize, zoom: f64, da: &DrawingArea) -> (f64, f64, f64, f64) {
    let wf = da.width().max(16) as f64;
    let hf = da.height().max(16) as f64;
    let (pw, ph) = pdf.doc.page_size(page_idx);
    let sw = (pw * zoom).min(wf - 6.0).max(16.0);
    let sh = (ph * zoom).min(hf - 6.0).max(16.0);
    let page_x = ((wf - sw) / 2.0).max(2.0);
    let page_y = ((hf - sh) / 2.0).max(2.0);
    (page_x, page_y, sw, sh)
}

fn widget_to_page_coords(
    pdf: &PdfTabData,
    page_idx: usize,
    zoom: f64,
    da: &DrawingArea,
    wx: f64,
    wy: f64,
) -> (f64, f64) {
    let (page_x, page_y, sw, sh) = page_layout_metrics(pdf, page_idx, zoom, da);
    let (pw, ph) = pdf.doc.page_size(page_idx);
    let px = ((wx - page_x) / sw.max(1.0) * pw).clamp(0.0, pw);
    let py = ((wy - page_y) / sh.max(1.0) * ph).clamp(0.0, ph);
    (px, py)
}

fn copy_text_to_clipboard(state: &Rc<RefCell<AppState>>, text: &str, msg: &str) {
    if text.trim().is_empty() {
        state
            .borrow()
            .status_left
            .set_text("No text detected in selected region");
        return;
    }
    if let Some(display) = gdk::Display::default() {
        display.clipboard().set_text(text);
        state.borrow().status_left.set_text(msg);
    }
}

fn speak_text_async(state: &Rc<RefCell<AppState>>, text: &str) {
    let clean = text.trim().to_string();
    if clean.is_empty() {
        state
            .borrow()
            .status_left
            .set_text("No text available to speak");
        return;
    }
    state
        .borrow()
        .status_left
        .set_text("Speaking selected text...");
    std::thread::spawn(move || {
        for bin in ["spd-say", "espeak-ng", "espeak"] {
            if let Ok(mut child) = Command::new(bin).arg(&clean).spawn() {
                let _ = child.wait();
                return;
            }
        }
    });
}

fn render_area_png_bytes(
    doc: &PdfDocument,
    page_idx: usize,
    rect: Rect2D,
    paper_mode: PaperMode,
) -> Option<Vec<u8>> {
    let scale = 2.0;
    let src = doc.render_page_surface(page_idx, scale, paper_mode)?;
    let (pw, ph) = doc.page_size(page_idx);
    let sx = src.width() as f64 / pw.max(1.0);
    let sy = src.height() as f64 / ph.max(1.0);
    let x0 = (rect.x * sx).floor() as i32;
    let y0 = (rect.y * sy).floor() as i32;
    let cw = (rect.w * sx).ceil().max(8.0) as i32;
    let ch = (rect.h * sy).ceil().max(8.0) as i32;

    let out = ImageSurface::create(Format::ARgb32, cw, ch).ok()?;
    let cr = Context::new(&out).ok()?;
    let _ = cr.set_source_surface(&src, -(x0 as f64), -(y0 as f64));
    let _ = cr.paint();
    drop(cr);

    let stride = out.stride() as usize;
    let raw = out.take_data().ok()?;
    let tex = gdk::MemoryTexture::new(
        cw,
        ch,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &glib::Bytes::from_owned(raw.to_vec()),
        stride,
    );
    Some(tex.save_to_png_bytes().to_vec())
}

fn copy_area_image(state: &Rc<RefCell<AppState>>, page_idx: usize, rect: Rect2D) {
    let bytes_opt = {
        let s = state.borrow();
        let pm = s.cfg.paper_mode;
        s.active_tab_vec_idx().and_then(|i| match &s.tabs[i].content {
            DocContent::Pdf(pdf) => render_area_png_bytes(&pdf.doc, page_idx, rect, pm),
            _ => None,
        })
    };
    if let Some(png) = bytes_opt {
        if let (Some(display), Ok(tex)) = (
            gdk::Display::default(),
            gdk::Texture::from_bytes(&glib::Bytes::from_owned(png)),
        ) {
            display.clipboard().set_texture(&tex);
            state
                .borrow()
                .status_left
                .set_text("Copied area image to clipboard");
        }
    }
}

fn prompt_save_area_image(state: &Rc<RefCell<AppState>>, page_idx: usize, rect: Rect2D) {
    let (win, bytes_opt) = {
        let s = state.borrow();
        let pm = s.cfg.paper_mode;
        let bytes = s.active_tab_vec_idx().and_then(|i| match &s.tabs[i].content {
            DocContent::Pdf(pdf) => render_area_png_bytes(&pdf.doc, page_idx, rect, pm),
            _ => None,
        });
        (s.window.clone(), bytes)
    };
    let Some(png) = bytes_opt else {
        return;
    };
    let filter = FileFilter::new();
    filter.set_name(Some("PNG Image (*.png)"));
    filter.add_suffix("png");
    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&filter);

    let dlg = FileDialog::builder()
        .title("Save Selected Area as Image")
        .initial_name(&format!("selection-page-{}.png", page_idx + 1))
        .filters(&filters)
        .modal(true)
        .build();
    let st = Rc::clone(state);
    dlg.save(Some(&win), gio::Cancellable::NONE, move |res| {
        if let Ok(gfile) = res {
            if let Some(p) = gfile.path() {
                let mut out_path = p;
                if out_path.extension().and_then(|e| e.to_str()) != Some("png") {
                    out_path.set_extension("png");
                }
                if fs::write(&out_path, &png).is_ok() {
                    st.borrow()
                        .status_left
                        .set_text(&format!("Saved selection PNG: {}", out_path.display()));
                }
            }
        }
    });
}

fn open_text_prompt_dialog(
    win: &ApplicationWindow,
    title: &str,
    placeholder: &str,
    initial_text: &str,
    on_commit: Box<dyn Fn(String)>,
) {
    let dlg = gtk::Window::builder()
        .title(title)
        .transient_for(win)
        .modal(true)
        .default_width(380)
        .resizable(false)
        .build();
    dlg.add_css_class("reader-window");

    let vbox = GtkBox::new(Orientation::Vertical, 10);
    vbox.set_margin_top(14);
    vbox.set_margin_bottom(14);
    vbox.set_margin_start(14);
    vbox.set_margin_end(14);

    let lbl = Label::new(Some(placeholder));
    lbl.set_xalign(0.0);
    let entry = Entry::builder()
        .text(initial_text)
        .placeholder_text(placeholder)
        .hexpand(true)
        .build();

    let btn_row = GtkBox::new(Orientation::Horizontal, 8);
    btn_row.set_halign(Align::End);
    let btn_cancel = Button::with_label("Cancel");
    let btn_ok = Button::with_label("Save");
    btn_ok.add_css_class("welcome-cta");
    btn_row.append(&btn_cancel);
    btn_row.append(&btn_ok);

    vbox.append(&lbl);
    vbox.append(&entry);
    vbox.append(&btn_row);
    dlg.set_child(Some(&vbox));

    {
        let d = dlg.clone();
        btn_cancel.connect_clicked(move |_| d.close());
    }
    let cb = Rc::new(on_commit);
    {
        let d = dlg.clone();
        let e = entry.clone();
        let f = Rc::clone(&cb);
        btn_ok.connect_clicked(move |_| {
            let txt = e.text().trim().to_string();
            f(txt);
            d.close();
        });
    }
    {
        let d = dlg.clone();
        let e = entry.clone();
        let f = Rc::clone(&cb);
        e.connect_activate(move |ent| {
            let txt = ent.text().trim().to_string();
            f(txt);
            d.close();
        });
    }
    dlg.present();
    entry.grab_focus();
}

fn push_annotation(state: &Rc<RefCell<AppState>>, mut annot: Annotation) {
    {
        let mut s = state.borrow_mut();
        let id = s.next_annot_id;
        s.next_annot_id += 1;
        annot.id = id;
        if let Some(idx) = s.active_tab_vec_idx() {
            if let DocContent::Pdf(pdf) = &mut s.tabs[idx].content {
                pdf.annotations.push(annot);
                pdf.dirty = true;
                pdf.queue_draw_all();
            }
        }
    }
    sync_header_and_status(state);
}

fn delete_annotation_by_id(state: &Rc<RefCell<AppState>>, annot_id: u64) {
    {
        let mut s = state.borrow_mut();
        if let Some(idx) = s.active_tab_vec_idx() {
            if let DocContent::Pdf(pdf) = &mut s.tabs[idx].content {
                let before = pdf.annotations.len();
                pdf.annotations.retain(|a| a.id != annot_id);
                if pdf.annotations.len() != before {
                    pdf.dirty = true;
                    pdf.queue_draw_all();
                }
            }
        }
    }
    sync_header_and_status(state);
}

fn undo_annotation(state: &Rc<RefCell<AppState>>) {
    let popped = {
        let mut s = state.borrow_mut();
        if let Some(idx) = s.active_tab_vec_idx() {
            if let DocContent::Pdf(pdf) = &mut s.tabs[idx].content {
                if let Some(last) = pdf.annotations.pop() {
                    pdf.dirty = true;
                    pdf.queue_draw_all();
                    Some(last.kind.label())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some(lbl) = popped {
        state
            .borrow()
            .status_left
            .set_text(&format!("Undid {lbl} annotation"));
        sync_header_and_status(state);
    }
}

fn clear_page_annotations(state: &Rc<RefCell<AppState>>) {
    let cleared = {
        let mut s = state.borrow_mut();
        if let Some(idx) = s.active_tab_vec_idx() {
            if let DocContent::Pdf(pdf) = &mut s.tabs[idx].content {
                let cur = pdf.current_page;
                let before = pdf.annotations.len();
                pdf.annotations.retain(|a| a.page_index != cur);
                let removed = before - pdf.annotations.len();
                if removed > 0 {
                    pdf.dirty = true;
                    pdf.queue_draw_all();
                }
                removed
            } else {
                0
            }
        } else {
            0
        }
    };
    state
        .borrow()
        .status_left
        .set_text(&format!("Cleared {cleared} annotation(s) on current page"));
    sync_header_and_status(state);
}

fn set_tool_mode(state: &Rc<RefCell<AppState>>, mode: ToolMode) {
    {
        let mut s = state.borrow_mut();
        s.tool_mode = mode;
        s.annot_drawing_active = false;
        if let Some(idx) = s.active_tab_vec_idx() {
            if let DocContent::Pdf(pdf) = &mut s.tabs[idx].content {
                pdf.clear_temp_overlays();
                pdf.queue_draw_all();
            }
        }
    }
    apply_theme_to_ui(&state.borrow());
    sync_header_and_status(state);
}

fn toggle_annot_bar(state: &Rc<RefCell<AppState>>, force: Option<bool>) {
    let open = {
        let mut s = state.borrow_mut();
        let next = force.unwrap_or(!s.annot_bar_open);
        s.annot_bar_open = next;
        s.annot_drawing_active = next;
        s.annot_revealer.set_reveal_child(next);
        if !next {
            if let Some(idx) = s.active_tab_vec_idx() {
                if let DocContent::Pdf(pdf) = &mut s.tabs[idx].content {
                    pdf.freehand_pts.clear();
                    pdf.polygon_pts = (None, Vec::new());
                    pdf.queue_draw_all();
                }
            }
        }
        next
    };
    let _ = open;
    apply_theme_to_ui(&state.borrow());
    sync_header_and_status(state);
}

fn set_annot_tool(state: &Rc<RefCell<AppState>>, tool: AnnotTool) {
    {
        let mut s = state.borrow_mut();
        s.annot_tool = tool;
        s.annot_drawing_active = true;
        s.annot_bar_open = true;
        s.annot_revealer.set_reveal_child(true);
        if tool == AnnotTool::Underline && s.annot_color == AnnotColor::YELLOW {
            s.annot_color = AnnotColor::BLACK;
        } else if tool == AnnotTool::Highlight && s.annot_color == AnnotColor::BLACK {
            s.annot_color = AnnotColor::YELLOW;
        }
    }
    apply_theme_to_ui(&state.borrow());
    sync_header_and_status(state);
}

fn set_annot_color(state: &Rc<RefCell<AppState>>, color: AnnotColor) {
    state.borrow_mut().annot_color = color;
    apply_theme_to_ui(&state.borrow());
}

fn add_user_bookmark(state: &Rc<RefCell<AppState>>, page_idx: usize) {
    let win = state.borrow().window.clone();
    let st = Rc::clone(state);
    open_text_prompt_dialog(
        &win,
        "Add Bookmark",
        &format!("Bookmark label for page {}:", page_idx + 1),
        &format!("Bookmark p.{}", page_idx + 1),
        Box::new(move |label| {
            let title = if label.is_empty() {
                format!("Bookmark p.{}", page_idx + 1)
            } else {
                label
            };
            {
                let mut s = st.borrow_mut();
                if let Some(idx) = s.active_tab_vec_idx() {
                    if let DocContent::Pdf(pdf) = &mut s.tabs[idx].content {
                        pdf.user_bookmarks.push((title.clone(), page_idx));
                    }
                }
                s.sidebar_tab = SidebarTab::Outline;
                s.cfg.show_sidebar = true;
                s.sidebar_box.set_visible(true);
            }
            apply_theme_to_ui(&st.borrow());
            rebuild_sidebar(&st);
            st.borrow()
                .status_left
                .set_text(&format!("Added bookmark on page {}", page_idx + 1));
        }),
    );
}

fn write_pdf_or_okular(pdf: &PdfTabData, target_path: &Path) -> Result<(), String> {
    let ext = target_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "okular" {
        save_okular_archive(
            target_path,
            &pdf.archive_doc_name,
            pdf.doc.raw_bytes(),
            &pdf.annotations,
        )
    } else {
        pdf.doc.save_with_annotations(&pdf.annotations, target_path)
    }
}

fn save_active_document(state: &Rc<RefCell<AppState>>) {
    let target_opt = {
        let s = state.borrow();
        let Some(idx) = s.active_tab_vec_idx() else {
            return;
        };
        let tab = &s.tabs[idx];
        match &tab.content {
            DocContent::Pdf(pdf) => Some((idx, tab.path.clone(), write_pdf_or_okular(pdf, &tab.path))),
            DocContent::Text(_) => None,
        }
    };

    let Some((idx, path, res)) = target_opt else {
        state
            .borrow()
            .status_left
            .set_text("Only PDF and .okular documents have annotations to save");
        return;
    };

    match res {
        Ok(()) => {
            {
                let mut s = state.borrow_mut();
                if let Some(tab) = s.tabs.get_mut(idx) {
                    if let DocContent::Pdf(pdf) = &mut tab.content {
                        pdf.dirty = false;
                    }
                }
                s.status_left
                    .set_text(&format!("Saved successfully: {}", path.display()));
            }
            sync_header_and_status(state);
        }
        Err(e) => {
            state
                .borrow()
                .status_left
                .set_text(&format!("Save error: {e}"));
        }
    }
}

fn save_active_document_as(state: &Rc<RefCell<AppState>>) {
    let (win, default_name) = {
        let s = state.borrow();
        let Some(idx) = s.active_tab_vec_idx() else {
            return;
        };
        if !matches!(s.tabs[idx].content, DocContent::Pdf(_)) {
            s.status_left
                .set_text("Save As supports PDF and Okular (.okular) documents");
            return;
        }
        (s.window.clone(), format!("{}-annotated.pdf", s.tabs[idx].stem))
    };

    let filter_pdf = FileFilter::new();
    filter_pdf.set_name(Some("PDF Document (*.pdf)"));
    filter_pdf.add_suffix("pdf");

    let filter_okular = FileFilter::new();
    filter_okular.set_name(Some("Okular Document Archive (*.okular)"));
    filter_okular.add_suffix("okular");

    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&filter_pdf);
    filters.append(&filter_okular);

    let dlg = FileDialog::builder()
        .title("Save Document As (PDF or Okular Archive)")
        .initial_name(&default_name)
        .filters(&filters)
        .modal(true)
        .build();

    let st = Rc::clone(state);
    dlg.save(Some(&win), gio::Cancellable::NONE, move |res| {
        if let Ok(gfile) = res {
            if let Some(mut out_path) = gfile.path() {
                if out_path.extension().is_none() {
                    out_path.set_extension("pdf");
                }
                let save_res = {
                    let s = st.borrow();
                    s.active_tab_vec_idx().and_then(|i| match &s.tabs[i].content {
                        DocContent::Pdf(pdf) => Some((i, write_pdf_or_okular(pdf, &out_path))),
                        _ => None,
                    })
                };
                if let Some((idx, Ok(()))) = save_res {
                    {
                        let mut s = st.borrow_mut();
                        let ext_okular = out_path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("okular"))
                            .unwrap_or(false);
                        if let Some(tab) = s.tabs.get_mut(idx) {
                            tab.path = out_path.clone();
                            tab.stem = out_path
                                .file_stem()
                                .and_then(|n| n.to_str())
                                .unwrap_or("Document")
                                .to_string();
                            if let DocContent::Pdf(pdf) = &mut tab.content {
                                pdf.dirty = false;
                                pdf.is_okular_archive = ext_okular;
                            }
                        }
                        s.cfg.push_recent(out_path.clone());
                        s.status_left
                            .set_text(&format!("Saved as: {}", out_path.display()));
                    }
                    sync_header_and_status(&st);
                } else if let Some((_, Err(e))) = save_res {
                    st.borrow()
                        .status_left
                        .set_text(&format!("Save As error: {e}"));
                }
            }
        }
    });
}

fn draw_dashed_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64, g: f64, b: f64) {
    cr.save().ok();
    cr.set_source_rgba(r, g, b, 0.16);
    cr.rectangle(x, y, w, h);
    let _ = cr.fill();
    cr.set_dash(&[6.0, 4.0], 0.0);
    cr.set_source_rgba(r, g, b, 0.92);
    cr.set_line_width(1.6);
    cr.rectangle(x, y, w, h);
    let _ = cr.stroke();
    cr.restore().ok();
}

fn draw_tool_overlays(
    cr: &Context,
    s: &AppState,
    pdf: &PdfTabData,
    page_idx: usize,
    page_x: f64,
    page_y: f64,
    zoom: f64,
    surf: Option<&ImageSurface>,
    pw: f64,
    ph: f64,
    sw: f64,
    sh: f64,
) {
    // 1. Persisted text selection highlights
    if let Some((sel_p, _, rects)) = &pdf.text_sel {
        if *sel_p == page_idx {
            cr.set_source_rgba(0.18, 0.52, 0.95, 0.32);
            for r in rects {
                cr.rectangle(
                    page_x + r.x * zoom,
                    page_y + r.y * zoom,
                    r.w * zoom,
                    r.h * zoom,
                );
                let _ = cr.fill();
            }
        }
    }

    // 2. Table Selection box & row/col dividers
    if let Some(tb) = &pdf.table_box {
        if tb.page_index == page_idx {
            let rx = page_x + tb.rect.x * zoom;
            let ry = page_y + tb.rect.y * zoom;
            let rw = tb.rect.w * zoom;
            let rh = tb.rect.h * zoom;
            cr.save().ok();
            cr.set_source_rgba(0.16, 0.65, 0.45, 0.10);
            cr.rectangle(rx, ry, rw, rh);
            let _ = cr.fill();
            cr.set_source_rgba(0.12, 0.68, 0.45, 0.95);
            cr.set_line_width(2.0);
            cr.rectangle(rx, ry, rw, rh);
            let _ = cr.stroke();

            cr.set_dash(&[4.0, 3.0], 0.0);
            cr.set_line_width(1.5);
            for &ry_pt in &tb.row_ys {
                let yy = page_y + ry_pt * zoom;
                cr.move_to(rx, yy);
                cr.line_to(rx + rw, yy);
                let _ = cr.stroke();
            }
            cr.set_source_rgba(0.92, 0.38, 0.15, 0.95);
            for &cx_pt in &tb.col_xs {
                let xx = page_x + cx_pt * zoom;
                cr.move_to(xx, ry);
                cr.line_to(xx, ry + rh);
                let _ = cr.stroke();
            }
            cr.restore().ok();
        }
    }

    // 3. Active drag preview (Zoom / Area / Table / Annotation shapes)
    if let (Some((sp, sx0, sy0)), Some((ep, ex1, ey1))) = (pdf.drag_start, pdf.drag_end) {
        if sp == page_idx && ep == page_idx {
            let rect = Rect2D::normalized(sx0, sy0, ex1, ey1);
            let vx = page_x + rect.x * zoom;
            let vy = page_y + rect.y * zoom;
            let vw = rect.w * zoom;
            let vh = rect.h * zoom;
            if s.annot_drawing_active {
                match s.annot_tool {
                    AnnotTool::Line => {
                        let preview = Annotation {
                            id: 0,
                            page_index: page_idx,
                            kind: AnnotTool::Line,
                            color: s.annot_color,
                            stroke_width: 2.5,
                            text: String::new(),
                            geometry: AnnotGeometry::Line {
                                x1: sx0,
                                y1: sy0,
                                x2: ex1,
                                y2: ey1,
                            },
                        };
                        draw_single_annotation(cr, &preview, page_x, page_y, zoom);
                    }
                    AnnotTool::Ellipse | AnnotTool::InlineNote | AnnotTool::Stamp => {
                        let preview = Annotation {
                            id: 0,
                            page_index: page_idx,
                            kind: if s.annot_tool == AnnotTool::Ellipse {
                                AnnotTool::Ellipse
                            } else {
                                AnnotTool::InlineNote
                            },
                            color: s.annot_color,
                            stroke_width: 2.2,
                            text: if s.annot_tool == AnnotTool::Stamp {
                                s.stamp_label.clone()
                            } else {
                                String::new()
                            },
                            geometry: AnnotGeometry::Rect(rect),
                        };
                        draw_single_annotation(cr, &preview, page_x, page_y, zoom);
                    }
                    AnnotTool::Highlight | AnnotTool::Underline => {
                        draw_dashed_rect(cr, vx, vy, vw, vh, 0.96, 0.72, 0.08);
                    }
                    _ => {}
                }
            } else {
                match s.tool_mode {
                    ToolMode::Zoom => draw_dashed_rect(cr, vx, vy, vw, vh, 0.14, 0.56, 0.96),
                    ToolMode::AreaSelect => draw_dashed_rect(cr, vx, vy, vw, vh, 0.95, 0.45, 0.12),
                    ToolMode::TableSelect => draw_dashed_rect(cr, vx, vy, vw, vh, 0.12, 0.68, 0.45),
                    _ => {}
                }
            }
        }
    }

    // 4. Live Freehand stroke preview
    if pdf.freehand_pts.len() >= 2 && pdf.freehand_pts[0].0 == page_idx {
        let (r, g, b, a) = s.annot_color.cairo_rgba(None);
        cr.save().ok();
        cr.set_source_rgba(r, g, b, a);
        cr.set_line_width((2.6 * zoom).max(1.8));
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.move_to(
            page_x + pdf.freehand_pts[0].1 * zoom,
            page_y + pdf.freehand_pts[0].2 * zoom,
        );
        for &(_, px, py) in &pdf.freehand_pts[1..] {
            cr.line_to(page_x + px * zoom, page_y + py * zoom);
        }
        let _ = cr.stroke();
        cr.restore().ok();
    }

    // 5. Live Polygon vertices preview
    if pdf.polygon_pts.0 == Some(page_idx) && !pdf.polygon_pts.1.is_empty() {
        let pts = &pdf.polygon_pts.1;
        let (r, g, b, _) = s.annot_color.cairo_rgba(None);
        cr.save().ok();
        cr.set_source_rgba(r, g, b, 0.92);
        cr.set_line_width(2.0);
        cr.move_to(page_x + pts[0].0 * zoom, page_y + pts[0].1 * zoom);
        for &(px, py) in &pts[1..] {
            cr.line_to(page_x + px * zoom, page_y + py * zoom);
        }
        if let Some((hp, hx, hy)) = pdf.hover_pt {
            if hp == page_idx {
                cr.line_to(page_x + hx * zoom, page_y + hy * zoom);
            }
        }
        let _ = cr.stroke();
        for &(px, py) in pts {
            cr.arc(
                page_x + px * zoom,
                page_y + py * zoom,
                3.5,
                0.0,
                std::f64::consts::TAU,
            );
            let _ = cr.fill();
        }
        cr.restore().ok();
    }

    // 6. 10x Magnifier Lens (Okular Tools -> Magnifier: 1 document px -> 10 widget px)
    if let Some((mp, px, py)) = pdf.magnifier_pos {
        if mp == page_idx {
            if let Some(surface) = surf {
                let lw = 260.0;
                let lh = 180.0;
                let cursor_wx = page_x + px / pw.max(1.0) * sw;
                let cursor_wy = page_y + py / ph.max(1.0) * sh;
                let lx = (cursor_wx - lw * 0.5).clamp(4.0, (page_x + sw - lw + 8.0).max(4.0));
                let ly = (cursor_wy - lh - 18.0).max(6.0);
                let cx = lx + lw * 0.5;
                let cy = ly + lh * 0.5;

                cr.save().ok();
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.35);
                cr.rectangle(lx + 3.0, ly + 4.0, lw, lh);
                let _ = cr.fill();

                cr.rectangle(lx, ly, lw, lh);
                cr.clip();

                cr.set_source_rgb(1.0, 1.0, 1.0);
                cr.rectangle(lx, ly, lw, lh);
                let _ = cr.fill();

                let src_x = px / pw.max(1.0) * surface.width() as f64;
                let src_y = py / ph.max(1.0) * surface.height() as f64;
                cr.save().ok();
                cr.translate(cx, cy);
                cr.scale(10.0, 10.0);
                let _ = cr.set_source_surface(surface, -src_x, -src_y);
                cr.source().set_filter(Filter::Nearest);
                let _ = cr.paint();
                cr.restore().ok();

                // Center reticle
                cr.set_source_rgba(0.95, 0.25, 0.2, 0.65);
                cr.set_line_width(1.0);
                cr.move_to(cx - 10.0, cy);
                cr.line_to(cx + 10.0, cy);
                cr.move_to(cx, cy - 10.0);
                cr.line_to(cx, cy + 10.0);
                let _ = cr.stroke();
                cr.restore().ok();

                cr.save().ok();
                cr.set_source_rgba(0.14, 0.56, 0.96, 0.95);
                cr.set_line_width(2.2);
                cr.rectangle(lx, ly, lw, lh);
                let _ = cr.stroke();
                cr.set_source_rgba(0.1, 0.12, 0.16, 0.86);
                cr.rectangle(lx + 6.0, ly + 6.0, 56.0, 18.0);
                let _ = cr.fill();
                cr.set_source_rgb(1.0, 1.0, 1.0);
                cr.set_font_size(10.5);
                cr.move_to(lx + 11.0, ly + 19.0);
                let _ = cr.show_text("10x Zoom");
                cr.restore().ok();
            }
        }
    }
}

fn jump_to_pdf_page(state: &Rc<RefCell<AppState>>, target_page: usize, scroll_to_page: bool) {
    let mut scroll_target: Option<(ScrolledWindow, f64)> = None;
    {
        let mut s = state.borrow_mut();
        let continuous = s.cfg.continuous_scroll;
        let Some(idx) = s.active_tab_vec_idx() else {
            return;
        };
        let zoom = s.tabs[idx].zoom;
        if let DocContent::Pdf(pdf) = &mut s.tabs[idx].content {
            let clamped = target_page.min(pdf.total_pages.saturating_sub(1));
            pdf.current_page = clamped;
            if !continuous {
                recompute_pdf_layout(pdf, zoom, false);
                scroll_target = Some((pdf.scroll.clone(), 0.0));
            } else if scroll_to_page {
                if let Some(&y) = pdf.page_y_offsets.get(clamped) {
                    scroll_target = Some((pdf.scroll.clone(), (y - PAGE_PAD).max(0.0)));
                }
            }
            pdf.queue_draw_all();
        }
    }

    if let Some((sw, y)) = scroll_target {
        state.borrow_mut().suppress_scroll_sync = true;
        sw.vadjustment().set_value(y);
        state.borrow_mut().suppress_scroll_sync = false;
    }

    sync_header_and_status(state);
    if state.borrow().sidebar_tab == SidebarTab::Outline {
        rebuild_sidebar(state);
    }
}

fn step_page(state: &Rc<RefCell<AppState>>, delta: isize) {
    let next_p = {
        let s = state.borrow();
        let Some(idx) = s.active_tab_vec_idx() else {
            return;
        };
        if let DocContent::Pdf(pdf) = &s.tabs[idx].content {
            let cur = pdf.current_page as isize + delta;
            cur.clamp(0, pdf.total_pages.saturating_sub(1) as isize) as usize
        } else {
            return;
        }
    };
    jump_to_pdf_page(state, next_p, true);
}

fn set_active_zoom(state: &Rc<RefCell<AppState>>, new_zoom: f64) {
    let clamped = new_zoom.clamp(0.45, 3.50);
    let mut scroll_restore: Option<(ScrolledWindow, f64)> = None;
    {
        let mut s = state.borrow_mut();
        let continuous = s.cfg.continuous_scroll;
        let Some(idx) = s.active_tab_vec_idx() else {
            return;
        };
        s.tabs[idx].zoom = clamped;
        match &mut s.tabs[idx].content {
            DocContent::Pdf(pdf) => {
                let cur_p = pdf.current_page;
                recompute_pdf_layout(pdf, clamped, continuous);
                if continuous {
                    if let Some(&y) = pdf.page_y_offsets.get(cur_p) {
                        scroll_restore = Some((pdf.scroll.clone(), (y - PAGE_PAD).max(0.0)));
                    }
                }
                pdf.queue_draw_all();
            }
            DocContent::Text(txt) => {
                // Adjust text font scaling cleanly via tag or CSS scale
                let table = txt.buffer.tag_table();
                if let Some(old) = table.lookup("zoom_scale") {
                    txt.buffer
                        .remove_tag(&old, &txt.buffer.start_iter(), &txt.buffer.end_iter());
                    table.remove(&old);
                }
                let tag = TextTag::builder().name("zoom_scale").scale(clamped).build();
                table.add(&tag);
                txt.buffer
                    .apply_tag(&tag, &txt.buffer.start_iter(), &txt.buffer.end_iter());
            }
        }
    }
    if let Some((sw, y)) = scroll_restore {
        state.borrow_mut().suppress_scroll_sync = true;
        sw.vadjustment().set_value(y);
        state.borrow_mut().suppress_scroll_sync = false;
    }
    sync_header_and_status(state);
}

fn adjust_zoom(state: &Rc<RefCell<AppState>>, delta: f64) {
    let cur = {
        let s = state.borrow();
        s.active_tab_vec_idx().map(|i| s.tabs[i].zoom)
    };
    if let Some(z) = cur {
        set_active_zoom(state, z + delta);
    }
}

fn fit_width_zoom(state: &Rc<RefCell<AppState>>) {
    let target = {
        let s = state.borrow();
        let Some(idx) = s.active_tab_vec_idx() else {
            return;
        };
        if let DocContent::Pdf(pdf) = &s.tabs[idx].content {
            let avail_w = (pdf.scroll.width() as f64 - PAGE_PAD * 2.0 - 24.0).max(200.0);
            let (pw, _) = pdf.doc.page_size(pdf.current_page);
            Some((avail_w / pw).clamp(0.45, 3.0))
        } else {
            Some(1.0)
        }
    };
    if let Some(z) = target {
        set_active_zoom(state, z);
    }
}

fn run_search_on_active_tab(state: &Rc<RefCell<AppState>>, query: &str) {
    let mut jump_pdf: Option<usize> = None;
    {
        let mut s = state.borrow_mut();
        let Some(idx) = s.active_tab_vec_idx() else {
            return;
        };
        match &mut s.tabs[idx].content {
            DocContent::Pdf(pdf) => {
                pdf.search_hits = pdf.doc.search_all_pages(query);
                pdf.active_hit = if pdf.search_hits.is_empty() {
                    None
                } else {
                    Some(0)
                };
                if let Some(hit) = pdf.search_hits.first() {
                    jump_pdf = Some(hit.page_index);
                }
                pdf.queue_draw_all();
            }
            DocContent::Text(txt) => {
                let table = txt.buffer.tag_table();
                for name in ["search_hit", "search_hit_active"] {
                    if let Some(old) = table.lookup(name) {
                        txt.buffer.remove_tag(
                            &old,
                            &txt.buffer.start_iter(),
                            &txt.buffer.end_iter(),
                        );
                        table.remove(&old);
                    }
                }
                txt.search_matches.clear();
                txt.active_match = None;

                let q = query.trim();
                if !q.is_empty() {
                    let hit_tag = TextTag::builder()
                        .name("search_hit")
                        .background("#f59e0b")
                        .foreground("#111111")
                        .weight(700)
                        .build();
                    let active_tag = TextTag::builder()
                        .name("search_hit_active")
                        .background("#f97316")
                        .foreground("#ffffff")
                        .weight(800)
                        .build();
                    table.add(&hit_tag);
                    table.add(&active_tag);

                    let full = txt
                        .buffer
                        .text(&txt.buffer.start_iter(), &txt.buffer.end_iter(), false)
                        .to_string();
                    let full_low = full.to_lowercase();
                    let q_low = q.to_lowercase();
                    let q_chars = q_low.chars().count() as i32;

                    for (byte_idx, _) in full_low.match_indices(&q_low) {
                        let start_c = full_low[..byte_idx].chars().count() as i32;
                        let end_c = start_c + q_chars;
                        txt.search_matches.push((start_c, end_c));
                        let it0 = txt.buffer.iter_at_offset(start_c);
                        let it1 = txt.buffer.iter_at_offset(end_c);
                        txt.buffer.apply_tag(&hit_tag, &it0, &it1);
                    }

                    if let Some(&(s0, e0)) = txt.search_matches.first() {
                        txt.active_match = Some(0);
                        let mut it0 = txt.buffer.iter_at_offset(s0);
                        let it1 = txt.buffer.iter_at_offset(e0);
                        txt.buffer.apply_tag(&active_tag, &it0, &it1);
                        txt.view.scroll_to_iter(&mut it0, 0.15, true, 0.0, 0.35);
                    }
                }
            }
        }
    }

    if let Some(p) = jump_pdf {
        jump_to_pdf_page(state, p, true);
    } else {
        sync_header_and_status(state);
    }
}

fn step_search_match(state: &Rc<RefCell<AppState>>, delta: isize) {
    let mut jump_pdf: Option<usize> = None;
    {
        let mut s = state.borrow_mut();
        let Some(idx) = s.active_tab_vec_idx() else {
            return;
        };
        match &mut s.tabs[idx].content {
            DocContent::Pdf(pdf) => {
                if pdf.search_hits.is_empty() {
                    return;
                }
                let n = pdf.search_hits.len() as isize;
                let cur = pdf.active_hit.unwrap_or(0) as isize;
                let next = ((cur + delta) % n + n) % n;
                pdf.active_hit = Some(next as usize);
                jump_pdf = Some(pdf.search_hits[next as usize].page_index);
                pdf.queue_draw_all();
            }
            DocContent::Text(txt) => {
                if txt.search_matches.is_empty() {
                    return;
                }
                let n = txt.search_matches.len() as isize;
                let cur = txt.active_match.unwrap_or(0) as isize;
                let next = (((cur + delta) % n + n) % n) as usize;
                txt.active_match = Some(next);

                let table = txt.buffer.tag_table();
                if let Some(active_tag) = table.lookup("search_hit_active") {
                    txt.buffer.remove_tag(
                        &active_tag,
                        &txt.buffer.start_iter(),
                        &txt.buffer.end_iter(),
                    );
                    let (s0, e0) = txt.search_matches[next];
                    let mut it0 = txt.buffer.iter_at_offset(s0);
                    let it1 = txt.buffer.iter_at_offset(e0);
                    txt.buffer.apply_tag(&active_tag, &it0, &it1);
                    txt.view.scroll_to_iter(&mut it0, 0.15, true, 0.0, 0.35);
                }
            }
        }
    }
    if let Some(p) = jump_pdf {
        jump_to_pdf_page(state, p, true);
    } else {
        sync_header_and_status(state);
    }
}

fn add_welcome_tab(state: &Rc<RefCell<AppState>>) {
    let th = *state.borrow().theme();
    let outer = GtkBox::new(Orientation::Vertical, 14);
    outer.set_valign(Align::Center);
    outer.set_halign(Align::Center);
    outer.set_margin_top(24);
    outer.set_margin_bottom(24);
    outer.set_margin_start(24);
    outer.set_margin_end(24);

    let icon_wrap = GtkBox::new(Orientation::Vertical, 0);
    icon_wrap.add_css_class("welcome-card");
    icon_wrap.set_halign(Align::Center);
    let book_ico = CairoIcon::new(IconKind::Book, 38, th.accent);
    icon_wrap.append(&book_ico.area);

    let title = Label::new(Some("Studio Document Reader V2"));
    title.add_css_class("welcome-title");

    let sub = Label::new(Some(
        "Pure Rust + GTK 4.11 + Google PDFium • Vector PDF, Markdown & Text",
    ));
    sub.add_css_class("welcome-sub");

    let open_btn = Button::with_label("Open PDF, Markdown or Text File (Ctrl+O)");
    open_btn.add_css_class("welcome-cta");
    open_btn.set_halign(Align::Center);
    {
        let st = Rc::clone(state);
        open_btn.connect_clicked(move |_| prompt_open_file(&st));
    }

    let pills_row = GtkBox::new(Orientation::Horizontal, 8);
    pills_row.set_halign(Align::Center);
    for text in [
        "Google PDFium Engine",
        "24 Studio Themes",
        "Night & Sepia Paper",
        "PDF & MD Search (Ctrl+F)",
    ] {
        let p = Label::new(Some(text));
        p.add_css_class("welcome-pill");
        pills_row.append(&p);
    }

    outer.append(&icon_wrap);
    outer.append(&title);
    outer.append(&sub);
    outer.append(&open_btn);
    outer.append(&pills_row);

    // Recent files quick list if any exist
    let recent: Vec<PathBuf> = state
        .borrow()
        .cfg
        .recent_files
        .iter()
        .filter(|p| p.exists())
        .take(5)
        .cloned()
        .collect();
    if !recent.is_empty() {
        let rec_box = GtkBox::new(Orientation::Vertical, 4);
        rec_box.add_css_class("welcome-card");
        rec_box.set_width_request(420);
        let hdr = Label::new(Some("Recent Documents"));
        hdr.add_css_class("muted-lbl");
        hdr.set_xalign(0.0);
        rec_box.append(&hdr);

        for p in recent {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Document")
                .to_string();
            let btn = Button::with_label(&name);
            btn.add_css_class("studio-tool-btn");
            let st = Rc::clone(state);
            let p_c = p.clone();
            btn.connect_clicked(move |_| open_document(&st, p_c.clone()));
            rec_box.append(&btn);
        }
        outer.append(&rec_box);
    }

    let tab_lbl = Label::new(Some("Welcome"));
    let mut s = state.borrow_mut();
    s.welcome_present = true;
    let page = s.notebook.append_page(&outer, Some(&tab_lbl));
    s.notebook.set_current_page(Some(page));
}

fn close_tab_by_id(state: &Rc<RefCell<AppState>>, tab_id: u64) {
    let need_welcome = {
        let mut s = state.borrow_mut();
        let Some(pos) = s.tab_vec_idx_by_id(tab_id) else {
            return;
        };
        s.tabs.remove(pos);
        s.notebook.remove_page(Some(pos as u32));
        s.tabs.is_empty()
    };

    if need_welcome {
        add_welcome_tab(state);
    }
    sync_header_and_status(state);
    rebuild_sidebar(state);
}

fn make_tab_header(
    state: &Rc<RefCell<AppState>>,
    tab_id: u64,
    icon_kind: IconKind,
    title: &str,
) -> GtkBox {
    let th = *state.borrow().theme();
    let hbox = GtkBox::new(Orientation::Horizontal, 6);
    hbox.set_direction(gtk::TextDirection::Ltr);
    let ico = CairoIcon::new(icon_kind, 14, th.accent);
    let char_len = title.chars().count().clamp(6, 20) as i32;
    let lbl = Label::new(Some(title));
    lbl.set_width_chars(char_len);
    lbl.set_max_width_chars(22);
    lbl.set_ellipsize(pango::EllipsizeMode::End);
    lbl.set_tooltip_text(Some(title));

    let btn_close = Button::with_label("✕");
    btn_close.add_css_class("tab-close-btn");
    btn_close.set_tooltip_text(Some("Close Tab (Ctrl+W)"));
    {
        let st = Rc::clone(state);
        btn_close.connect_clicked(move |_| close_tab_by_id(&st, tab_id));
    }

    hbox.append(&ico.area);
    hbox.append(&lbl);
    hbox.append(&btn_close);
    hbox
}

fn show_area_popover(
    state: &Rc<RefCell<AppState>>,
    area: &DrawingArea,
    wx: f64,
    wy: f64,
    page_idx: usize,
    rect: Rect2D,
) {
    let pop = Popover::builder().has_arrow(true).build();
    let vbox = GtkBox::new(Orientation::Vertical, 4);
    vbox.set_margin_top(6);
    vbox.set_margin_bottom(6);
    vbox.set_margin_start(6);
    vbox.set_margin_end(6);

    let add_btn = |lbl: &str| {
        let b = Button::with_label(lbl);
        b.add_css_class("search-nav-btn");
        vbox.append(&b);
        b
    };

    let b_copy_txt = add_btn("Copy Text in Area");
    let b_speak = add_btn("Speak Selected Text");
    let b_copy_img = add_btn("Copy Area Image");
    let b_save_img = add_btn("Save Area as PNG...");

    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_copy_txt.connect_clicked(move |_| {
            let txt = {
                let s = st.borrow();
                s.active_tab_vec_idx()
                    .and_then(|i| match &s.tabs[i].content {
                        DocContent::Pdf(pdf) => Some(
                            pdf.doc
                                .extract_text_in_rect(page_idx, rect.x, rect.y, rect.w, rect.h),
                        ),
                        _ => None,
                    })
                    .unwrap_or_default()
            };
            copy_text_to_clipboard(&st, &txt, "Copied selected area text to clipboard");
            p.popdown();
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_speak.connect_clicked(move |_| {
            let txt = {
                let s = st.borrow();
                s.active_tab_vec_idx()
                    .and_then(|i| match &s.tabs[i].content {
                        DocContent::Pdf(pdf) => Some(
                            pdf.doc
                                .extract_text_in_rect(page_idx, rect.x, rect.y, rect.w, rect.h),
                        ),
                        _ => None,
                    })
                    .unwrap_or_default()
            };
            speak_text_async(&st, &txt);
            p.popdown();
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_copy_img.connect_clicked(move |_| {
            copy_area_image(&st, page_idx, rect);
            p.popdown();
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_save_img.connect_clicked(move |_| {
            p.popdown();
            prompt_save_area_image(&st, page_idx, rect);
        });
    }

    pop.set_child(Some(&vbox));
    pop.set_parent(area);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(wx as i32, wy as i32, 1, 1)));
    pop.connect_closed(|p| p.unparent());
    pop.popup();
}

fn show_text_popover(
    state: &Rc<RefCell<AppState>>,
    area: &DrawingArea,
    wx: f64,
    wy: f64,
    page_idx: usize,
    sel_text: String,
    sel_rects: Vec<PdfSearchRect>,
) {
    let pop = Popover::builder().has_arrow(true).build();
    let vbox = GtkBox::new(Orientation::Vertical, 4);
    vbox.set_margin_top(6);
    vbox.set_margin_bottom(6);
    vbox.set_margin_start(6);
    vbox.set_margin_end(6);

    let add_btn = |lbl: &str| {
        let b = Button::with_label(lbl);
        b.add_css_class("search-nav-btn");
        vbox.append(&b);
        b
    };
    let b_copy = add_btn("Copy Text");
    let b_speak = add_btn("Speak Selected Text");
    let b_hi = add_btn("Highlight Selection (Yellow)");
    let b_ul = add_btn("Underline Selection (Black)");

    let quads: Vec<Rect2D> = sel_rects
        .into_iter()
        .map(|r| Rect2D {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        })
        .collect();

    {
        let st = Rc::clone(state);
        let p = pop.clone();
        let t = sel_text.clone();
        b_copy.connect_clicked(move |_| {
            copy_text_to_clipboard(&st, &t, "Copied selected text to clipboard");
            p.popdown();
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        let t = sel_text.clone();
        b_speak.connect_clicked(move |_| {
            speak_text_async(&st, &t);
            p.popdown();
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        let q = quads.clone();
        b_hi.connect_clicked(move |_| {
            push_annotation(
                &st,
                Annotation {
                    id: 0,
                    page_index: page_idx,
                    kind: AnnotTool::Highlight,
                    color: AnnotColor::YELLOW,
                    stroke_width: 2.0,
                    text: String::new(),
                    geometry: AnnotGeometry::Quads(q.clone()),
                },
            );
            p.popdown();
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        let q = quads;
        b_ul.connect_clicked(move |_| {
            push_annotation(
                &st,
                Annotation {
                    id: 0,
                    page_index: page_idx,
                    kind: AnnotTool::Underline,
                    color: AnnotColor::BLACK,
                    stroke_width: 2.0,
                    text: String::new(),
                    geometry: AnnotGeometry::Quads(q.clone()),
                },
            );
            p.popdown();
        });
    }

    pop.set_child(Some(&vbox));
    pop.set_parent(area);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(wx as i32, wy as i32, 1, 1)));
    pop.connect_closed(|p| p.unparent());
    pop.popup();
}

fn show_table_popover(
    state: &Rc<RefCell<AppState>>,
    area: &DrawingArea,
    wx: f64,
    wy: f64,
) {
    let pop = Popover::builder().has_arrow(true).build();
    let vbox = GtkBox::new(Orientation::Vertical, 4);
    vbox.set_margin_top(6);
    vbox.set_margin_bottom(6);
    vbox.set_margin_start(6);
    vbox.set_margin_end(6);

    let b_tsv = Button::with_label("Copy Table (TSV)");
    b_tsv.add_css_class("search-nav-btn");
    let b_md = Button::with_label("Copy Table (Markdown)");
    b_md.add_css_class("search-nav-btn");
    let b_clear = Button::with_label("Clear Table Selection");
    b_clear.add_css_class("search-nav-btn");
    vbox.append(&b_tsv);
    vbox.append(&b_md);
    vbox.append(&b_clear);

    let copy_fmt = |markdown: bool, msg: &'static str| {
        let st = Rc::clone(state);
        let p = pop.clone();
        move || {
            let extracted = {
                let s = st.borrow();
                s.active_tab_vec_idx().and_then(|i| match &s.tabs[i].content {
                    DocContent::Pdf(pdf) => pdf.table_box.as_ref().map(|tb| {
                        pdf.doc.extract_table(
                            tb.page_index,
                            tb.rect.x,
                            tb.rect.y,
                            tb.rect.w,
                            tb.rect.h,
                            &tb.row_ys,
                            &tb.col_xs,
                            markdown,
                        )
                    }),
                    _ => None,
                })
            };
            if let Some(txt) = extracted {
                copy_text_to_clipboard(&st, &txt, msg);
            }
            p.popdown();
        }
    };

    let c1 = copy_fmt(false, "Copied TSV table to clipboard");
    b_tsv.connect_clicked(move |_| c1());
    let c2 = copy_fmt(true, "Copied Markdown table to clipboard");
    b_md.connect_clicked(move |_| c2());
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_clear.connect_clicked(move |_| {
            {
                let mut s = st.borrow_mut();
                if let Some(i) = s.active_tab_vec_idx() {
                    if let DocContent::Pdf(pdf) = &mut s.tabs[i].content {
                        pdf.table_box = None;
                        pdf.queue_draw_all();
                    }
                }
            }
            p.popdown();
        });
    }

    pop.set_child(Some(&vbox));
    pop.set_parent(area);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(wx as i32, wy as i32, 1, 1)));
    pop.connect_closed(|p| p.unparent());
    pop.popup();
}

fn show_browse_popover(
    state: &Rc<RefCell<AppState>>,
    area: &DrawingArea,
    wx: f64,
    wy: f64,
    page_idx: usize,
) {
    let pop = Popover::builder().has_arrow(true).build();
    let vbox = GtkBox::new(Orientation::Vertical, 4);
    vbox.set_margin_top(6);
    vbox.set_margin_bottom(6);
    vbox.set_margin_start(6);
    vbox.set_margin_end(6);

    let add_btn = |lbl: &str| {
        let b = Button::with_label(lbl);
        b.add_css_class("search-nav-btn");
        vbox.append(&b);
        b
    };

    let b_bm = add_btn("Add Bookmark on This Page");
    let b_fit = add_btn("Fit to Width");
    let b_100 = add_btn("Actual Size (100%)");
    let b_ann = add_btn("Toggle Annotations Toolbar (F6)");

    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_bm.connect_clicked(move |_| {
            p.popdown();
            add_user_bookmark(&st, page_idx);
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_fit.connect_clicked(move |_| {
            fit_width_zoom(&st);
            p.popdown();
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_100.connect_clicked(move |_| {
            set_active_zoom(&st, 1.0);
            p.popdown();
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_ann.connect_clicked(move |_| {
            toggle_annot_bar(&st, None);
            p.popdown();
        });
    }

    pop.set_child(Some(&vbox));
    pop.set_parent(area);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(wx as i32, wy as i32, 1, 1)));
    pop.connect_closed(|p| p.unparent());
    pop.popup();
}

fn open_annot_text_editor(state: &Rc<RefCell<AppState>>, annot_id: u64, current_text: &str) {
    let win = state.borrow().window.clone();
    let st = Rc::clone(state);
    open_text_prompt_dialog(
        &win,
        "Edit Annotation Text",
        "Comment / Text:",
        current_text,
        Box::new(move |new_txt| {
            {
                let mut s = st.borrow_mut();
                if let Some(i) = s.active_tab_vec_idx() {
                    if let DocContent::Pdf(pdf) = &mut s.tabs[i].content {
                        if let Some(a) = pdf.annotations.iter_mut().find(|a| a.id == annot_id) {
                            a.text = new_txt;
                            pdf.dirty = true;
                            pdf.queue_draw_all();
                        }
                    }
                }
            }
            sync_header_and_status(&st);
        }),
    );
}

fn show_annot_popover(
    state: &Rc<RefCell<AppState>>,
    area: &DrawingArea,
    wx: f64,
    wy: f64,
    annot_id: u64,
    current_text: String,
) {
    let pop = Popover::builder().has_arrow(true).build();
    let vbox = GtkBox::new(Orientation::Vertical, 4);
    vbox.set_margin_top(6);
    vbox.set_margin_bottom(6);
    vbox.set_margin_start(6);
    vbox.set_margin_end(6);

    let b_edit = Button::with_label("Edit Annotation Text...");
    b_edit.add_css_class("search-nav-btn");
    let b_del = Button::with_label("Delete Annotation");
    b_del.add_css_class("search-nav-btn");
    vbox.append(&b_edit);
    vbox.append(&b_del);

    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_edit.connect_clicked(move |_| {
            p.popdown();
            open_annot_text_editor(&st, annot_id, &current_text);
        });
    }
    {
        let st = Rc::clone(state);
        let p = pop.clone();
        b_del.connect_clicked(move |_| {
            delete_annotation_by_id(&st, annot_id);
            p.popdown();
        });
    }

    pop.set_child(Some(&vbox));
    pop.set_parent(area);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(wx as i32, wy as i32, 1, 1)));
    pop.connect_closed(|p| p.unparent());
    pop.popup();
}

fn attach_page_interactions(
    state: &Rc<RefCell<AppState>>,
    tab_id: u64,
    page_idx: usize,
    area: &DrawingArea,
) {
    // 1. Pointer Motion: Polygon rubberband line + Magnifier hover
    let motion = EventControllerMotion::new();
    {
        let st = Rc::clone(state);
        let da = area.clone();
        motion.connect_motion(move |_, wx, wy| {
            let mut s = st.borrow_mut();
            let annot_active = s.annot_drawing_active;
            let annot_tool = s.annot_tool;
            let tool = s.tool_mode;
            let Some(pos) = s.tab_vec_idx_by_id(tab_id) else {
                return;
            };
            let zoom = s.tabs[pos].zoom;
            let DocContent::Pdf(pdf) = &mut s.tabs[pos].content else {
                return;
            };
            let (px, py) = widget_to_page_coords(pdf, page_idx, zoom, &da, wx, wy);
            pdf.hover_pt = Some((page_idx, px, py));
            if annot_active && annot_tool == AnnotTool::Polygon && !pdf.polygon_pts.1.is_empty() {
                da.queue_draw();
            } else if !annot_active && tool == ToolMode::Magnifier && pdf.magnifier_pos.is_some() {
                pdf.magnifier_pos = Some((page_idx, px, py));
                da.queue_draw();
            }
        });
    }
    area.add_controller(motion);

    // 2. Left-Button Drag + Click Gesture
    let drag = GestureDrag::new();
    {
        let st = Rc::clone(state);
        let da = area.clone();
        drag.connect_drag_begin(move |_, wx, wy| {
            let mut s = st.borrow_mut();
            let annot_active = s.annot_drawing_active;
            let annot_tool = s.annot_tool;
            let tool = s.tool_mode;
            let Some(pos) = s.tab_vec_idx_by_id(tab_id) else {
                return;
            };
            let zoom = s.tabs[pos].zoom;
            let DocContent::Pdf(pdf) = &mut s.tabs[pos].content else {
                return;
            };
            let (px, py) = widget_to_page_coords(pdf, page_idx, zoom, &da, wx, wy);
            pdf.current_page = page_idx;
            pdf.browse_drag_moved = false;

            if annot_active {
                match annot_tool {
                    AnnotTool::Freehand => {
                        pdf.freehand_pts.clear();
                        pdf.freehand_pts.push((page_idx, px, py));
                    }
                    AnnotTool::Highlight
                    | AnnotTool::Underline
                    | AnnotTool::InlineNote
                    | AnnotTool::Line
                    | AnnotTool::Ellipse
                    | AnnotTool::Stamp => {
                        pdf.drag_start = Some((page_idx, px, py));
                        pdf.drag_end = Some((page_idx, px, py));
                    }
                    _ => {}
                }
            } else {
                match tool {
                    ToolMode::Browse => {
                        let hx = pdf.scroll.hadjustment().value();
                        let vy = pdf.scroll.vadjustment().value();
                        pdf.browse_pan_origin = Some((hx, vy));
                    }
                    ToolMode::Magnifier => {
                        pdf.magnifier_pos = Some((page_idx, px, py));
                        da.queue_draw();
                    }
                    ToolMode::Zoom
                    | ToolMode::AreaSelect
                    | ToolMode::TextSelect
                    | ToolMode::TableSelect => {
                        pdf.drag_start = Some((page_idx, px, py));
                        pdf.drag_end = Some((page_idx, px, py));
                    }
                }
            }
        });
    }

    {
        let st = Rc::clone(state);
        let da = area.clone();
        drag.connect_drag_update(move |ctrl, dx, dy| {
            let Some((start_wx, start_wy)) = ctrl.start_point() else {
                return;
            };
            let cur_wx = start_wx + dx;
            let cur_wy = start_wy + dy;
            let moved = dx.abs() > 5.0 || dy.abs() > 5.0;

            let pan_target: Option<(gtk::Adjustment, f64, gtk::Adjustment, f64)> = {
                let mut s = st.borrow_mut();
                let annot_active = s.annot_drawing_active;
                let annot_tool = s.annot_tool;
                let tool = s.tool_mode;
                let Some(pos) = s.tab_vec_idx_by_id(tab_id) else {
                    return;
                };
                let zoom = s.tabs[pos].zoom;
                let DocContent::Pdf(pdf) = &mut s.tabs[pos].content else {
                    return;
                };
                if moved {
                    pdf.browse_drag_moved = true;
                }
                let (px, py) = widget_to_page_coords(pdf, page_idx, zoom, &da, cur_wx, cur_wy);

                if annot_active {
                    match annot_tool {
                        AnnotTool::Freehand => {
                            pdf.freehand_pts.push((page_idx, px, py));
                            da.queue_draw();
                        }
                        AnnotTool::Highlight | AnnotTool::Underline => {
                            pdf.drag_end = Some((page_idx, px, py));
                            if let Some((_, sx0, sy0)) = pdf.drag_start {
                                let (txt, rects) =
                                    pdf.doc.select_text_between(page_idx, sx0, sy0, px, py);
                                if !rects.is_empty() {
                                    pdf.text_sel = Some((page_idx, txt, rects));
                                }
                            }
                            da.queue_draw();
                        }
                        AnnotTool::InlineNote
                        | AnnotTool::Line
                        | AnnotTool::Ellipse
                        | AnnotTool::Stamp => {
                            pdf.drag_end = Some((page_idx, px, py));
                            da.queue_draw();
                        }
                        _ => {}
                    }
                    None
                } else {
                    match tool {
                        ToolMode::Browse => {
                            if pdf.browse_pan_origin.is_some() {
                                let hadj = pdf.scroll.hadjustment();
                                let vadj = pdf.scroll.vadjustment();
                                let nx = (hadj.value() - dx).clamp(
                                    hadj.lower(),
                                    (hadj.upper() - hadj.page_size()).max(hadj.lower()),
                                );
                                let ny = (vadj.value() - dy).clamp(
                                    vadj.lower(),
                                    (vadj.upper() - vadj.page_size()).max(vadj.lower()),
                                );
                                Some((hadj, nx, vadj, ny))
                            } else {
                                None
                            }
                        }
                        ToolMode::Magnifier => {
                            pdf.magnifier_pos = Some((page_idx, px, py));
                            da.queue_draw();
                            None
                        }
                        ToolMode::TextSelect => {
                            pdf.drag_end = Some((page_idx, px, py));
                            if let Some((_, sx0, sy0)) = pdf.drag_start {
                                let (txt, rects) =
                                    pdf.doc.select_text_between(page_idx, sx0, sy0, px, py);
                                pdf.text_sel = if rects.is_empty() {
                                    None
                                } else {
                                    Some((page_idx, txt, rects))
                                };
                            }
                            da.queue_draw();
                            None
                        }
                        ToolMode::Zoom | ToolMode::AreaSelect | ToolMode::TableSelect => {
                            pdf.drag_end = Some((page_idx, px, py));
                            da.queue_draw();
                            None
                        }
                    }
                }
            };

            if let Some((hadj, nx, vadj, ny)) = pan_target {
                hadj.set_value(nx);
                vadj.set_value(ny);
            }
        });
    }

    {
        let st = Rc::clone(state);
        let da = area.clone();
        drag.connect_drag_end(move |ctrl, dx, dy| {
            let Some((start_wx, start_wy)) = ctrl.start_point() else {
                return;
            };
            let end_wx = start_wx + dx;
            let end_wy = start_wy + dy;
            let shift = ctrl.current_event_state().contains(gdk::ModifierType::SHIFT_MASK);

            enum EndAction {
                None,
                JumpPage(usize),
                OpenUri(String),
                EditAnnot(u64, String),
                PromptNewAnnot(AnnotTool, Rect2D, AnnotColor, String),
                AreaPopover(Rect2D),
                ZoomRect {
                    new_zoom: f64,
                    center_nx: f64,
                    center_ny: f64,
                },
            }

            let action = {
                let mut s = st.borrow_mut();
                let annot_active = s.annot_drawing_active;
                let annot_tool = s.annot_tool;
                let annot_color = s.annot_color;
                let stamp_label = s.stamp_label.clone();
                let tool = s.tool_mode;
                let win = s.window.clone();
                let _ = &win;

                let Some(pos) = s.tab_vec_idx_by_id(tab_id) else {
                    return;
                };
                let alloc_id = s.next_annot_id;
                s.next_annot_id += 1;
                let old_zoom = s.tabs[pos].zoom;
                let DocContent::Pdf(pdf) = &mut s.tabs[pos].content else {
                    return;
                };

                let (sx0, sy0) = widget_to_page_coords(pdf, page_idx, old_zoom, &da, start_wx, start_wy);
                let (ex1, ey1) = widget_to_page_coords(pdf, page_idx, old_zoom, &da, end_wx, end_wy);
                let drag_moved = pdf.browse_drag_moved || dx.abs() > 5.0 || dy.abs() > 5.0;
                pdf.browse_pan_origin = None;
                pdf.browse_drag_moved = false;

                if annot_active {
                    let rect = Rect2D::normalized(sx0, sy0, ex1, ey1);
                    match annot_tool {
                        AnnotTool::Highlight | AnnotTool::Underline => {
                            let mut quads: Vec<Rect2D> = pdf
                                .text_sel
                                .take()
                                .map(|(_, _, rs)| {
                                    rs.into_iter()
                                        .map(|r| Rect2D {
                                            x: r.x,
                                            y: r.y,
                                            w: r.w,
                                            h: r.h,
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            if quads.is_empty() && rect.w > 8.0 && rect.h > 6.0 {
                                quads.push(rect);
                            }
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            if !quads.is_empty() {
                                let id = alloc_id;
                                pdf.annotations.push(Annotation {
                                    id,
                                    page_index: page_idx,
                                    kind: annot_tool,
                                    color: annot_color,
                                    stroke_width: 2.2,
                                    text: String::new(),
                                    geometry: AnnotGeometry::Quads(quads),
                                });
                                pdf.dirty = true;
                            }
                            da.queue_draw();
                            EndAction::None
                        }
                        AnnotTool::PopupNote => {
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            EndAction::PromptNewAnnot(
                                AnnotTool::PopupNote,
                                Rect2D { x: sx0, y: sy0, w: 24.0, h: 24.0 },
                                annot_color,
                                String::new(),
                            )
                        }
                        AnnotTool::Typewriter => {
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            EndAction::PromptNewAnnot(
                                AnnotTool::Typewriter,
                                Rect2D { x: sx0, y: sy0, w: 200.0, h: 32.0 },
                                annot_color,
                                String::new(),
                            )
                        }
                        AnnotTool::InlineNote => {
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            let r = if drag_moved && rect.w > 24.0 && rect.h > 18.0 {
                                rect
                            } else {
                                Rect2D { x: sx0, y: sy0, w: 180.0, h: 86.0 }
                            };
                            EndAction::PromptNewAnnot(
                                AnnotTool::InlineNote,
                                r,
                                annot_color,
                                String::new(),
                            )
                        }
                        AnnotTool::Stamp => {
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            let r = if drag_moved && rect.w > 30.0 && rect.h > 16.0 {
                                rect
                            } else {
                                Rect2D { x: sx0, y: sy0, w: 140.0, h: 36.0 }
                            };
                            let id = alloc_id;
                            pdf.annotations.push(Annotation {
                                id,
                                page_index: page_idx,
                                kind: AnnotTool::Stamp,
                                color: annot_color,
                                stroke_width: 2.2,
                                text: stamp_label,
                                geometry: AnnotGeometry::Rect(r),
                            });
                            pdf.dirty = true;
                            da.queue_draw();
                            EndAction::None
                        }
                        AnnotTool::Freehand => {
                            let pts: Vec<(f64, f64)> =
                                pdf.freehand_pts.drain(..).map(|(_, x, y)| (x, y)).collect();
                            if pts.len() >= 2 {
                                let id = alloc_id;
                                pdf.annotations.push(Annotation {
                                    id,
                                    page_index: page_idx,
                                    kind: AnnotTool::Freehand,
                                    color: annot_color,
                                    stroke_width: 2.6,
                                    text: String::new(),
                                    geometry: AnnotGeometry::Points(pts),
                                });
                                pdf.dirty = true;
                            }
                            da.queue_draw();
                            EndAction::None
                        }
                        AnnotTool::Line => {
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            if drag_moved {
                                let id = alloc_id;
                                pdf.annotations.push(Annotation {
                                    id,
                                    page_index: page_idx,
                                    kind: AnnotTool::Line,
                                    color: annot_color,
                                    stroke_width: 2.5,
                                    text: String::new(),
                                    geometry: AnnotGeometry::Line {
                                        x1: sx0,
                                        y1: sy0,
                                        x2: ex1,
                                        y2: ey1,
                                    },
                                });
                                pdf.dirty = true;
                            }
                            da.queue_draw();
                            EndAction::None
                        }
                        AnnotTool::Ellipse => {
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            if drag_moved && rect.w > 6.0 && rect.h > 6.0 {
                                let id = alloc_id;
                                pdf.annotations.push(Annotation {
                                    id,
                                    page_index: page_idx,
                                    kind: AnnotTool::Ellipse,
                                    color: annot_color,
                                    stroke_width: 2.4,
                                    text: String::new(),
                                    geometry: AnnotGeometry::Rect(rect),
                                });
                                pdf.dirty = true;
                            }
                            da.queue_draw();
                            EndAction::None
                        }
                        AnnotTool::Polygon => {
                            if pdf.polygon_pts.0 != Some(page_idx) {
                                pdf.polygon_pts = (Some(page_idx), Vec::new());
                            }
                            let close_snap = pdf
                                .polygon_pts
                                .1
                                .first()
                                .map(|&(fx, fy)| {
                                    pdf.polygon_pts.1.len() >= 3 && (sx0 - fx).hypot(sy0 - fy) < 12.0
                                })
                                .unwrap_or(false);
                            if close_snap {
                                let pts = std::mem::take(&mut pdf.polygon_pts.1);
                                pdf.polygon_pts.0 = None;
                                let id = alloc_id;
                                pdf.annotations.push(Annotation {
                                    id,
                                    page_index: page_idx,
                                    kind: AnnotTool::Polygon,
                                    color: annot_color,
                                    stroke_width: 2.4,
                                    text: String::new(),
                                    geometry: AnnotGeometry::Points(pts),
                                });
                                pdf.dirty = true;
                            } else {
                                pdf.polygon_pts.1.push((sx0, sy0));
                            }
                            da.queue_draw();
                            EndAction::None
                        }
                    }
                } else {
                    match tool {
                        ToolMode::Browse => {
                            if !drag_moved {
                                if let Some(hit_id) =
                                    hit_test_annotation(&pdf.annotations, page_idx, sx0, sy0)
                                {
                                    if let Some(a) = pdf.annotations.iter().find(|x| x.id == hit_id) {
                                        EndAction::EditAnnot(hit_id, a.text.clone())
                                    } else {
                                        EndAction::None
                                    }
                                } else {
                                    match pdf.doc.link_at_point(page_idx, sx0, sy0) {
                                        Some(PdfLinkTarget::Page(target_p)) => {
                                            EndAction::JumpPage(target_p)
                                        }
                                        Some(PdfLinkTarget::Uri(uri)) => EndAction::OpenUri(uri),
                                        None => EndAction::None,
                                    }
                                }
                            } else {
                                EndAction::None
                            }
                        }
                        ToolMode::Zoom => {
                            let rect = Rect2D::normalized(sx0, sy0, ex1, ey1);
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            if drag_moved && rect.w > 12.0 && rect.h > 12.0 {
                                let old_hx = pdf.scroll.hadjustment().value();
                                let old_vy = pdf.scroll.vadjustment().value();
                                pdf.zoom_history.push((old_zoom, old_hx, old_vy));
                                let (pw, ph) = pdf.doc.page_size(page_idx);
                                let vp_w = (pdf.scroll.width() as f64 - 40.0).max(200.0);
                                let vp_h = (pdf.scroll.height() as f64 - 40.0).max(200.0);
                                let target_zoom = (vp_w / rect.w)
                                    .min(vp_h / rect.h)
                                    .clamp(old_zoom * 1.1, 3.50);
                                let cx = (rect.x + rect.w * 0.5) / pw.max(1.0);
                                let cy = (rect.y + rect.h * 0.5) / ph.max(1.0);
                                da.queue_draw();
                                EndAction::ZoomRect {
                                    new_zoom: target_zoom,
                                    center_nx: cx,
                                    center_ny: cy,
                                }
                            } else {
                                da.queue_draw();
                                EndAction::None
                            }
                        }
                        ToolMode::AreaSelect => {
                            let rect = Rect2D::normalized(sx0, sy0, ex1, ey1);
                            if drag_moved && rect.w > 10.0 && rect.h > 10.0 {
                                da.queue_draw();
                                EndAction::AreaPopover(rect)
                            } else {
                                pdf.drag_start = None;
                                pdf.drag_end = None;
                                da.queue_draw();
                                EndAction::None
                            }
                        }
                        ToolMode::TextSelect => {
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            da.queue_draw();
                            EndAction::None
                        }
                        ToolMode::TableSelect => {
                            let rect = Rect2D::normalized(sx0, sy0, ex1, ey1);
                            pdf.drag_start = None;
                            pdf.drag_end = None;
                            if drag_moved && rect.w > 24.0 && rect.h > 20.0 {
                                let rows = pdf.doc.detect_table_rows(
                                    page_idx, rect.x, rect.y, rect.w, rect.h,
                                );
                                pdf.table_box = Some(TableBox {
                                    page_index: page_idx,
                                    rect,
                                    row_ys: rows,
                                    col_xs: Vec::new(),
                                });
                            } else if !drag_moved {
                                if let Some(tb) = &mut pdf.table_box {
                                    if tb.page_index == page_idx && tb.rect.contains(sx0, sy0, 4.0)
                                    {
                                        let tol = 8.0 / old_zoom.max(0.5);
                                        if let Some(ri) = tb
                                            .row_ys
                                            .iter()
                                            .position(|&ry| (ry - sy0).abs() <= tol)
                                        {
                                            tb.row_ys.remove(ri);
                                        } else if let Some(ci) = tb
                                            .col_xs
                                            .iter()
                                            .position(|&cx| (cx - sx0).abs() <= tol)
                                        {
                                            tb.col_xs.remove(ci);
                                        } else if shift {
                                            tb.row_ys.push(sy0);
                                            tb.row_ys.sort_by(|a, b| a.total_cmp(b));
                                        } else {
                                            tb.col_xs.push(sx0);
                                            tb.col_xs.sort_by(|a, b| a.total_cmp(b));
                                        }
                                    }
                                }
                            }
                            da.queue_draw();
                            EndAction::None
                        }
                        ToolMode::Magnifier => {
                            pdf.magnifier_pos = None;
                            da.queue_draw();
                            EndAction::None
                        }
                    }
                }
            };

            match action {
                EndAction::None => sync_header_and_status(&st),
                EndAction::JumpPage(tp) => jump_to_pdf_page(&st, tp, true),
                EndAction::OpenUri(uri) => {
                    let win = st.borrow().window.clone();
                    UriLauncher::new(&uri).launch(Some(&win), gio::Cancellable::NONE, |_| {});
                }
                EndAction::EditAnnot(id, txt) => open_annot_text_editor(&st, id, &txt),
                EndAction::PromptNewAnnot(kind, rect, color, initial) => {
                    let win = st.borrow().window.clone();
                    let st2 = Rc::clone(&st);
                    let title = match kind {
                        AnnotTool::PopupNote => "New Pop-up Note",
                        AnnotTool::Typewriter => "Typewriter Text",
                        _ => "New Inline Note",
                    };
                    open_text_prompt_dialog(
                        &win,
                        title,
                        "Enter note text:",
                        &initial,
                        Box::new(move |txt| {
                            if txt.is_empty() {
                                return;
                            }
                            let geom = match kind {
                                AnnotTool::PopupNote | AnnotTool::Typewriter => AnnotGeometry::Point {
                                    x: rect.x,
                                    y: rect.y,
                                },
                                _ => AnnotGeometry::Rect(rect),
                            };
                            push_annotation(
                                &st2,
                                Annotation {
                                    id: 0,
                                    page_index: page_idx,
                                    kind,
                                    color,
                                    stroke_width: 2.0,
                                    text: txt,
                                    geometry: geom,
                                },
                            );
                        }),
                    );
                }
                EndAction::AreaPopover(rect) => {
                    show_area_popover(&st, &da, end_wx, end_wy, page_idx, rect);
                }
                EndAction::ZoomRect {
                    new_zoom,
                    center_nx,
                    center_ny,
                } => {
                    set_active_zoom(&st, new_zoom);
                    let scroll_info = {
                        let s = st.borrow();
                        s.tab_vec_idx_by_id(tab_id).and_then(|pos| {
                            if let DocContent::Pdf(pdf) = &s.tabs[pos].content {
                                let (pw, ph) = pdf.doc.page_size(page_idx);
                                let page_y = pdf.page_y_offsets.get(page_idx).copied().unwrap_or(PAGE_PAD);
                                let target_y = (page_y + center_ny * ph * new_zoom
                                    - pdf.scroll.vadjustment().page_size() * 0.5)
                                    .max(0.0);
                                let target_x = (center_nx * pw * new_zoom
                                    - pdf.scroll.hadjustment().page_size() * 0.5)
                                    .max(0.0);
                                Some((pdf.scroll.clone(), target_x, target_y))
                            } else {
                                None
                            }
                        })
                    };
                    if let Some((sw, tx, ty)) = scroll_info {
                        sw.hadjustment().set_value(tx);
                        sw.vadjustment().set_value(ty);
                    }
                }
            }
        });
    }
    area.add_controller(drag);

    // 3. Right-Click Gesture (button 3) — Context Menus, Zoom Undo, Polygon Finish, Annot Edit
    let rclick = GestureClick::new();
    rclick.set_button(3);
    {
        let st = Rc::clone(state);
        let da = area.clone();
        rclick.connect_released(move |_, _, wx, wy| {
            enum RightAction {
                None,
                RestoreZoom {
                    zoom: f64,
                    hx: f64,
                    vy: f64,
                    sw: ScrolledWindow,
                },
                AreaMenu(Rect2D),
                TextMenu(String, Vec<PdfSearchRect>),
                TableMenu,
                BrowseMenu,
                AnnotMenu(u64, String),
            }

            let act = {
                let mut s = st.borrow_mut();
                let annot_active = s.annot_drawing_active;
                let annot_tool = s.annot_tool;
                let annot_color = s.annot_color;
                let tool = s.tool_mode;
                let Some(pos) = s.tab_vec_idx_by_id(tab_id) else {
                    return;
                };
                let alloc_id = s.next_annot_id;
                s.next_annot_id += 1;
                let cur_zoom = s.tabs[pos].zoom;
                let DocContent::Pdf(pdf) = &mut s.tabs[pos].content else {
                    return;
                };
                let (px, py) = widget_to_page_coords(pdf, page_idx, cur_zoom, &da, wx, wy);

                if annot_active && annot_tool == AnnotTool::Polygon && pdf.polygon_pts.1.len() >= 3
                {
                    let pts = std::mem::take(&mut pdf.polygon_pts.1);
                    pdf.polygon_pts.0 = None;
                    let id = alloc_id;
                    pdf.annotations.push(Annotation {
                        id,
                        page_index: page_idx,
                        kind: AnnotTool::Polygon,
                        color: annot_color,
                        stroke_width: 2.4,
                        text: String::new(),
                        geometry: AnnotGeometry::Points(pts),
                    });
                    pdf.dirty = true;
                    da.queue_draw();
                    RightAction::None
                } else if let Some(hit_id) = hit_test_annotation(&pdf.annotations, page_idx, px, py)
                {
                    let txt = pdf
                        .annotations
                        .iter()
                        .find(|a| a.id == hit_id)
                        .map(|a| a.text.clone())
                        .unwrap_or_default();
                    RightAction::AnnotMenu(hit_id, txt)
                } else {
                    match tool {
                        ToolMode::Zoom => {
                            if let Some((prev_z, hx, vy)) = pdf.zoom_history.pop() {
                                RightAction::RestoreZoom {
                                    zoom: prev_z,
                                    hx,
                                    vy,
                                    sw: pdf.scroll.clone(),
                                }
                            } else {
                                RightAction::RestoreZoom {
                                    zoom: 1.0,
                                    hx: 0.0,
                                    vy: 0.0,
                                    sw: pdf.scroll.clone(),
                                }
                            }
                        }
                        ToolMode::AreaSelect => {
                            if let (Some((sp, x0, y0)), Some((ep, x1, y1))) =
                                (pdf.drag_start, pdf.drag_end)
                            {
                                if sp == page_idx && ep == page_idx {
                                    RightAction::AreaMenu(Rect2D::normalized(x0, y0, x1, y1))
                                } else {
                                    RightAction::BrowseMenu
                                }
                            } else {
                                RightAction::BrowseMenu
                            }
                        }
                        ToolMode::TextSelect => {
                            if let Some((sp, txt, rects)) = &pdf.text_sel {
                                if *sp == page_idx && !txt.is_empty() {
                                    RightAction::TextMenu(txt.clone(), rects.clone())
                                } else {
                                    RightAction::BrowseMenu
                                }
                            } else {
                                RightAction::BrowseMenu
                            }
                        }
                        ToolMode::TableSelect => {
                            if pdf
                                .table_box
                                .as_ref()
                                .map(|tb| tb.page_index == page_idx)
                                .unwrap_or(false)
                            {
                                RightAction::TableMenu
                            } else {
                                RightAction::BrowseMenu
                            }
                        }
                        ToolMode::Browse | ToolMode::Magnifier => RightAction::BrowseMenu,
                    }
                }
            };

            match act {
                RightAction::None => sync_header_and_status(&st),
                RightAction::RestoreZoom { zoom, hx, vy, sw } => {
                    set_active_zoom(&st, zoom);
                    sw.hadjustment().set_value(hx);
                    sw.vadjustment().set_value(vy);
                }
                RightAction::AreaMenu(rect) => {
                    show_area_popover(&st, &da, wx, wy, page_idx, rect);
                }
                RightAction::TextMenu(txt, rects) => {
                    show_text_popover(&st, &da, wx, wy, page_idx, txt, rects);
                }
                RightAction::TableMenu => show_table_popover(&st, &da, wx, wy),
                RightAction::BrowseMenu => show_browse_popover(&st, &da, wx, wy, page_idx),
                RightAction::AnnotMenu(id, txt) => {
                    show_annot_popover(&st, &da, wx, wy, id, txt);
                }
            }
        });
    }
    area.add_controller(rclick);
}

fn open_document(state: &Rc<RefCell<AppState>>, path: PathBuf) {
    if !path.exists() {
        return;
    }

    // If already open in a tab, just switch to it!
    {
        let s = state.borrow();
        if let Some(pos) = s.tabs.iter().position(|t| t.path == path) {
            s.notebook.set_current_page(Some(pos as u32));
            return;
        }
    }

    // Record in recent files + update active folder for sidebar Files tab
    {
        let mut s = state.borrow_mut();
        s.cfg.push_recent(path.clone());
        if let Some(parent) = path.parent() {
            s.current_folder = Some(parent.to_path_buf());
        }
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Document")
        .to_string();

    if ext == "pdf" || ext == "okular" {
        let is_okular = ext == "okular";
        let loaded = if is_okular {
            load_okular_archive(&path).and_then(|(doc_name, bytes, annots)| {
                PdfDocument::open_bytes(bytes).map(|doc| (doc, doc_name, annots))
            })
        } else {
            let doc_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("document.pdf")
                .to_string();
            PdfDocument::open(&path).map(|doc| (doc, doc_name, Vec::new()))
        };

        match loaded {
            Ok((doc, archive_doc_name, loaded_annots)) => {
                let doc_rc = Rc::new(doc);
                let total_pages = doc_rc.page_count();
                let bookmarks = doc_rc.extract_outline();
                let next_id_bump = loaded_annots
                    .iter()
                    .map(|a| a.id)
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1);

                // One lightweight DrawingArea per page inside a centered vertical GtkBox:
                // GTK 4 renders visible pages lazily and NEVER hits the 8192px GPU texture limit!
                let pages_box = GtkBox::new(Orientation::Vertical, PAGE_GAP as i32);
                pages_box.set_margin_top(PAGE_PAD as i32);
                pages_box.set_margin_bottom(PAGE_PAD as i32);
                pages_box.set_margin_start(PAGE_PAD as i32);
                pages_box.set_margin_end(PAGE_PAD as i32);
                pages_box.set_halign(Align::Center);
                pages_box.set_valign(Align::Start);

                let cursor_name = active_cursor_name(&state.borrow());
                let mut page_areas = Vec::with_capacity(total_pages);
                for _ in 0..total_pages {
                    let area = DrawingArea::new();
                    area.set_halign(Align::Center);
                    area.set_valign(Align::Start);
                    area.set_cursor_from_name(Some(cursor_name));
                    pages_box.append(&area);
                    page_areas.push(area);
                }

                let scroll = ScrolledWindow::builder()
                    .hexpand(true)
                    .vexpand(true)
                    .child(&pages_box)
                    .build();

                // Ctrl + Mouse Wheel Zoom directly over PDF scroll area
                let wheel = EventControllerScroll::new(EventControllerScrollFlags::VERTICAL);
                wheel.set_propagation_phase(PropagationPhase::Capture);
                {
                    let st = Rc::clone(state);
                    wheel.connect_scroll(move |ctrl, _dx, dy| {
                        let mods = ctrl.current_event_state();
                        if mods.contains(gdk::ModifierType::CONTROL_MASK) {
                            let delta = if dy < 0.0 { 0.12 } else { -0.12 };
                            adjust_zoom(&st, delta);
                            return glib::Propagation::Stop;
                        }
                        glib::Propagation::Proceed
                    });
                }
                scroll.add_controller(wheel);

                let tab_id = {
                    let mut s = state.borrow_mut();
                    if s.welcome_present {
                        s.notebook.remove_page(Some(0));
                        s.welcome_present = false;
                    }
                    s.next_annot_id = s.next_annot_id.max(next_id_bump);
                    let id = s.next_tab_id;
                    s.next_tab_id += 1;

                    let initial_zoom = 1.0;
                    let continuous = s.cfg.continuous_scroll;
                    let mut pdf_data = PdfTabData {
                        doc: doc_rc,
                        current_page: 0,
                        total_pages,
                        page_areas: page_areas.clone(),
                        scroll: scroll.clone(),
                        bookmarks,
                        user_bookmarks: Vec::new(),
                        cache: HashMap::new(),
                        cache_order: Vec::new(),
                        search_hits: Vec::new(),
                        active_hit: None,
                        page_y_offsets: Vec::new(),
                        annotations: loaded_annots,
                        dirty: false,
                        is_okular_archive: is_okular,
                        archive_doc_name,
                        zoom_history: Vec::new(),
                        drag_start: None,
                        drag_end: None,
                        browse_pan_origin: None,
                        browse_drag_moved: false,
                        text_sel: None,
                        table_box: None,
                        magnifier_pos: None,
                        freehand_pts: Vec::new(),
                        polygon_pts: (None, Vec::new()),
                        hover_pt: None,
                    };
                    recompute_pdf_layout(&mut pdf_data, initial_zoom, continuous);

                    s.tabs.push(ReaderTab {
                        id,
                        path: path.clone(),
                        stem: stem.clone(),
                        zoom: initial_zoom,
                        content: DocContent::Pdf(pdf_data),
                    });
                    id
                };

                // Track current visible page smoothly while scrolling in Continuous mode
                {
                    let st_scroll = Rc::clone(state);
                    scroll.vadjustment().connect_value_changed(move |adj| {
                        let changed = {
                            let Ok(mut s) = st_scroll.try_borrow_mut() else {
                                return;
                            };
                            if s.suppress_scroll_sync || !s.cfg.continuous_scroll {
                                false
                            } else if let Some(pos) = s.tab_vec_idx_by_id(tab_id) {
                                let mid_y = adj.value() + adj.page_size() * 0.35;
                                if let DocContent::Pdf(pdf) = &mut s.tabs[pos].content {
                                    let mut best = pdf.current_page;
                                    for (i, &py) in pdf.page_y_offsets.iter().enumerate() {
                                        if py <= mid_y {
                                            best = i;
                                        } else {
                                            break;
                                        }
                                    }
                                    if best != pdf.current_page {
                                        pdf.current_page = best;
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                }
                            } else {
                                false
                            }
                        };
                        if changed {
                            sync_header_and_status(&st_scroll);
                        }
                    });
                }

                // Wire independent Cairo draw_func + Okular pointer tools per page
                for (page_idx, area) in page_areas.into_iter().enumerate() {
                    attach_page_interactions(state, tab_id, page_idx, &area);
                    let st_draw = Rc::clone(state);
                    area.set_draw_func(move |da, cr, w, h| {
                        let mut s = st_draw.borrow_mut();
                        let paper_mode = s.cfg.paper_mode;
                        let th = *s.theme();
                        let Some(pos) = s.tab_vec_idx_by_id(tab_id) else {
                            return;
                        };
                        let zoom = s.tabs[pos].zoom;
                        let scale_factor = da.scale_factor().max(1) as f64;
                        let wf = w as f64;
                        let hf = h as f64;

                        // Populate LRU cache via &mut s.tabs[pos], then borrow immutable &*s for overlays
                        let (pw, ph, sw, sh, page_x, page_y, key) = {
                            let DocContent::Pdf(pdf) = &mut s.tabs[pos].content else {
                                return;
                            };
                            let (pw, ph) = pdf.doc.page_size(page_idx);
                            let sw = (pw * zoom).min(wf - 6.0).max(16.0);
                            let sh = (ph * zoom).min(hf - 6.0).max(16.0);
                            let page_x = ((wf - sw) / 2.0).max(2.0);
                            let page_y = ((hf - sh) / 2.0).max(2.0);

                            // Subtle studio page drop shadow
                            cr.set_source_rgba(0.0, 0.0, 0.0, if th.is_dark { 0.35 } else { 0.14 });
                            cr.rectangle(page_x + 3.0, page_y + 4.0, sw, sh);
                            let _ = cr.fill();

                            let render_scale = zoom * scale_factor;
                            let zoom_key = (render_scale * 1000.0).round() as i32;
                            let pm_key = paper_mode_key(paper_mode);
                            let key = (page_idx, zoom_key, pm_key);

                            if !pdf.cache.contains_key(&key) {
                                if let Some(surf) =
                                    pdf.doc.render_page_surface(page_idx, render_scale, paper_mode)
                                {
                                    if pdf.cache_order.len() >= 24 {
                                        let oldest = pdf.cache_order.remove(0);
                                        pdf.cache.remove(&oldest);
                                    }
                                    pdf.cache.insert(key, surf);
                                    pdf.cache_order.push(key);
                                }
                            }
                            (pw, ph, sw, sh, page_x, page_y, key)
                        };

                        let DocContent::Pdf(pdf) = &s.tabs[pos].content else {
                            return;
                        };
                        let surf_opt = pdf.cache.get(&key);

                        if let Some(surf) = surf_opt {
                            let _ = cr.save();
                            cr.translate(page_x, page_y);
                            let sx = sw / surf.width().max(1) as f64;
                            let sy = sh / surf.height().max(1) as f64;
                            cr.scale(sx, sy);
                            let _ = cr.set_source_surface(surf, 0.0, 0.0);
                            let _ = cr.paint();
                            let _ = cr.restore();
                        }

                        // Crisp subtle border around page
                        cr.set_source_rgba(
                            if th.is_dark { 1.0 } else { 0.0 },
                            if th.is_dark { 1.0 } else { 0.0 },
                            if th.is_dark { 1.0 } else { 0.0 },
                            0.12,
                        );
                        cr.set_line_width(1.0);
                        cr.rectangle(page_x + 0.5, page_y + 0.5, sw - 1.0, sh - 1.0);
                        let _ = cr.stroke();

                        // Saved Annotations
                        draw_annotations(cr, &pdf.annotations, page_idx, page_x, page_y, zoom);

                        // PDF Text Search Highlights
                        for (hit_idx, hit) in pdf.search_hits.iter().enumerate() {
                            if hit.page_index != page_idx {
                                continue;
                            }
                            let is_active = pdf.active_hit == Some(hit_idx);
                            for r in &hit.rects {
                                let rx = page_x + r.x * zoom;
                                let ry = page_y + r.y * zoom;
                                let rw = r.w * zoom;
                                let rh = r.h * zoom;
                                if is_active {
                                    cr.set_source_rgba(0.98, 0.45, 0.09, 0.45);
                                } else {
                                    cr.set_source_rgba(0.96, 0.62, 0.04, 0.32);
                                }
                                cr.rectangle(rx, ry, rw, rh);
                                let _ = cr.fill_preserve();
                                if is_active {
                                    cr.set_source_rgba(0.98, 0.45, 0.09, 0.95);
                                    cr.set_line_width(1.6);
                                    let _ = cr.stroke();
                                } else {
                                    cr.new_path();
                                }
                            }
                        }

                        // Active Tool & Magnifier Overlays
                        draw_tool_overlays(
                            cr, &s, pdf, page_idx, page_x, page_y, zoom, surf_opt, pw, ph, sw, sh,
                        );
                    });
                }

                let header = make_tab_header(state, tab_id, IconKind::PdfBadge, &stem);
                let page_num = state.borrow().notebook.append_page(&scroll, Some(&header));
                state.borrow().notebook.set_current_page(Some(page_num));
                let sw_reset = scroll.clone();
                glib::idle_add_local_once(move || {
                    sw_reset.vadjustment().set_value(0.0);
                    sw_reset.hadjustment().set_value(0.0);
                });
                sync_header_and_status(state);
                rebuild_sidebar(state);
                return;
            }
            Err(err) => {
                state
                    .borrow()
                    .status_left
                    .set_text(&format!("PDF Open Error: {err}"));
                return;
            }
        }
    }

    // Markdown or Plain Text / Source Code
    let bytes = fs::read(&path).unwrap_or_default();
    let raw_text = String::from_utf8_lossy(&bytes).to_string();
    let is_markdown = ext == "md" || ext == "markdown";
    let th = *state.borrow().theme();

    let buffer = TextBuffer::new(None);
    let mut headings = Vec::new();
    if is_markdown {
        populate_markdown_buffer(&buffer, &raw_text, &mut headings, &th);
    } else {
        populate_numbered_text_buffer(&buffer, &raw_text);
    }

    let text_view = TextView::with_buffer(&buffer);
    text_view.set_editable(false);
    text_view.set_cursor_visible(false);
    text_view.set_wrap_mode(WrapMode::WordChar);
    text_view.set_top_margin(20);
    text_view.set_bottom_margin(24);
    text_view.set_left_margin(28);
    text_view.set_right_margin(28);
    text_view.add_css_class(if is_markdown {
        "studio-textview"
    } else {
        "studio-codeview"
    });

    let scroll = ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&text_view)
        .build();

    // Ctrl + Wheel zoom on Text/Markdown too
    let wheel = EventControllerScroll::new(EventControllerScrollFlags::VERTICAL);
    wheel.set_propagation_phase(PropagationPhase::Capture);
    {
        let st = Rc::clone(state);
        wheel.connect_scroll(move |ctrl, _dx, dy| {
            if ctrl
                .current_event_state()
                .contains(gdk::ModifierType::CONTROL_MASK)
            {
                adjust_zoom(&st, if dy < 0.0 { 0.10 } else { -0.10 });
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    scroll.add_controller(wheel);

    let tab_id = {
        let mut s = state.borrow_mut();
        if s.welcome_present {
            s.notebook.remove_page(Some(0));
            s.welcome_present = false;
        }
        let id = s.next_tab_id;
        s.next_tab_id += 1;
        s.tabs.push(ReaderTab {
            id,
            path: path.clone(),
            stem: stem.clone(),
            zoom: 1.0,
            content: DocContent::Text(TextTabData {
                is_markdown,
                raw_text,
                buffer,
                view: text_view,
                headings,
                search_matches: Vec::new(),
                active_match: None,
            }),
        });
        id
    };

    let icon_kind = if is_markdown {
        IconKind::MdBadge
    } else {
        IconKind::TxtBadge
    };
    let header = make_tab_header(state, tab_id, icon_kind, &stem);
    let page_num = state.borrow().notebook.append_page(&scroll, Some(&header));
    state.borrow().notebook.set_current_page(Some(page_num));
    sync_header_and_status(state);
    rebuild_sidebar(state);
}

fn populate_numbered_text_buffer(buffer: &TextBuffer, raw_text: &str) {
    let mut formatted = String::with_capacity(raw_text.len() + 256);
    for (i, line) in raw_text.lines().enumerate() {
        formatted.push_str(&format!("{:>4} │ {}\n", i + 1, line));
    }
    buffer.set_text(&formatted);
}

fn populate_markdown_buffer(
    buffer: &TextBuffer,
    raw_text: &str,
    headings: &mut Vec<(i32, String)>,
    th: &StudioTheme,
) {
    let accent_hex = th.accent.hex();
    let tag_h1 = TextTag::builder()
        .weight(800)
        .scale(1.55)
        .foreground(&accent_hex)
        .build();
    let tag_h2 = TextTag::builder()
        .weight(700)
        .scale(1.28)
        .foreground(&accent_hex)
        .build();
    let tag_h3 = TextTag::builder().weight(700).scale(1.12).build();
    let tag_code = TextTag::builder()
        .family("monospace")
        .background(if th.is_dark {
            "rgba(255,255,255,0.08)"
        } else {
            "rgba(15,23,42,0.07)"
        })
        .build();
    let tag_quote = TextTag::builder()
        .style(pango::Style::Italic)
        .left_margin(18)
        .build();

    let table = buffer.tag_table();
    table.add(&tag_h1);
    table.add(&tag_h2);
    table.add(&tag_h3);
    table.add(&tag_code);
    table.add(&tag_quote);

    buffer.set_text("");
    let mut iter = buffer.end_iter();
    let mut in_code_block = false;

    for line in raw_text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            buffer.insert(&mut iter, "\n");
            continue;
        }
        if in_code_block {
            buffer.insert_with_tags(&mut iter, &format!("  {line}\n"), &[&tag_code]);
            continue;
        }
        let offset = iter.offset();
        if let Some(h1) = trimmed.strip_prefix("# ") {
            headings.push((offset, h1.to_string()));
            buffer.insert_with_tags(&mut iter, &format!("{h1}\n\n"), &[&tag_h1]);
        } else if let Some(h2) = trimmed.strip_prefix("## ") {
            headings.push((offset, format!("  • {h2}")));
            buffer.insert_with_tags(&mut iter, &format!("{h2}\n\n"), &[&tag_h2]);
        } else if let Some(h3) = trimmed.strip_prefix("### ") {
            headings.push((offset, format!("    ◦ {h3}")));
            buffer.insert_with_tags(&mut iter, &format!("{h3}\n"), &[&tag_h3]);
        } else if let Some(q) = trimmed.strip_prefix("> ") {
            buffer.insert_with_tags(&mut iter, &format!("▎ {q}\n"), &[&tag_quote]);
        } else {
            buffer.insert(&mut iter, &format!("{line}\n"));
        }
    }
}

fn prompt_open_file(state: &Rc<RefCell<AppState>>) {
    let filter = FileFilter::new();
    filter.set_name(Some("Documents (PDF, Okular, Markdown, Text)"));
    for ext in SUPPORTED_EXTS {
        filter.add_suffix(ext);
    }
    let filters = gio::ListStore::new::<FileFilter>();
    filters.append(&filter);

    let win = state.borrow().window.clone();
    let dlg = FileDialog::builder()
        .title("Open PDF, Okular, Markdown, or Text Document")
        .filters(&filters)
        .modal(true)
        .build();

    let st = Rc::clone(state);
    dlg.open_multiple(Some(&win), gio::Cancellable::NONE, move |res| {
        if let Ok(files) = res {
            for i in 0..files.n_items() {
                if let Some(obj) = files.item(i) {
                    if let Ok(gfile) = obj.downcast::<gio::File>() {
                        if let Some(p) = gfile.path() {
                            open_document(&st, p);
                        }
                    }
                }
            }
        }
    });
}

fn prompt_open_folder(state: &Rc<RefCell<AppState>>) {
    let win = state.borrow().window.clone();
    let dlg = FileDialog::builder()
        .title("Open Documents Folder in Sidebar")
        .modal(true)
        .build();

    let st = Rc::clone(state);
    dlg.select_folder(Some(&win), gio::Cancellable::NONE, move |res| {
        if let Ok(gfile) = res {
            if let Some(folder) = gfile.path() {
                {
                    let mut s = st.borrow_mut();
                    s.current_folder = Some(folder.clone());
                    s.cfg.last_folder = Some(folder);
                    s.cfg.show_sidebar = true;
                    s.sidebar_tab = SidebarTab::Files;
                    s.sidebar_box.set_visible(true);
                    s.cfg.save();
                }
                apply_theme_to_ui(&st.borrow());
                rebuild_sidebar(&st);
            }
        }
    });
}

fn show_about_dialog(win: &ApplicationWindow) {
    let dlg = gtk::AboutDialog::builder()
        .transient_for(win)
        .modal(true)
        .program_name("Studio Document Reader V3")
        .version("3.0.0 (Pure Rust • GTK 4 • Google PDFium • Okular-Class Edition)")
        .authors(vec!["Shay Kadosh (System Architect & Lead Developer)"])
        .copyright("© 2000–2026 Shay Kadosh. All Rights Reserved.")
        .comments(
            "• 100% Native Rust + GTK 4 Hardware-Accelerated Studio UI\n\
             • Google PDFium Engine (HiDPI PDF Rendering, Text/Table Selection & Direct Save)\n\
             • Okular Tools: Browse, Zoom Box, Area Selection + TTS + PNG Export, Table Split/Merge, 10× Magnifier\n\
             • 10 Annotation Types + .okular Document Archives (Save / Save As / Open)\n\
             • Draggable Resizable Sidebar, Night/Sepia Eye-Care Modes & 24 Studio Themes",
        )
        .build();
    dlg.present();
}

fn build_ui(app: &Application) {
    let cfg = ReaderConfig::load();
    let initial_theme = *StudioTheme::by_index(cfg.theme_idx);

    let css_provider = CssProvider::new();
    css_provider.load_from_string(&initial_theme.to_gtk_css());
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk::STYLE_PROVIDER_PRIORITY_USER + 100,
        );
    }

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Studio Reader V3 — PDF, Okular, Markdown & Text")
        .default_width(1220)
        .default_height(820)
        .icon_name(APP_ID)
        .show_menubar(true)
        .build();
    window.add_css_class("reader-window");

    let root = GtkBox::new(Orientation::Vertical, 0);

    // ── 1. Studio Vector Toolbar ─────────────────────────────────────────────
    let toolbar = GtkBox::new(Orientation::Horizontal, 4);
    toolbar.add_css_class("studio-toolbar");

    let tb_open = ToolbarButton::new(IconKind::Open, "Open", "Open File (Ctrl+O)", &initial_theme);
    let tb_prev = ToolbarButton::new(IconKind::Prev, "Prev", "Previous Page (PageUp)", &initial_theme);

    let page_box = GtkBox::new(Orientation::Horizontal, 3);
    page_box.add_css_class("page-box");
    page_box.set_valign(Align::Center);
    let page_entry = Entry::builder()
        .text("—")
        .width_chars(3)
        .max_width_chars(5)
        .xalign(0.5)
        .build();
    page_entry.add_css_class("page-entry");
    let page_total_lbl = Label::new(Some("/ —"));
    page_total_lbl.add_css_class("muted-lbl");
    page_box.append(&page_entry);
    page_box.append(&page_total_lbl);

    let tb_next = ToolbarButton::new(IconKind::Next, "Next", "Next Page (PageDown)", &initial_theme);
    let tb_find = ToolbarButton::new(IconKind::Search, "Find", "Find in Document (Ctrl+F)", &initial_theme);
    let tb_zoom_out = ToolbarButton::new(IconKind::ZoomOut, "Zoom -", "Zoom Out (Ctrl+-)", &initial_theme);

    let zoom_btn = Button::with_label("100%");
    zoom_btn.add_css_class("zoom-badge");
    zoom_btn.set_valign(Align::Center);
    zoom_btn.set_tooltip_text(Some("Reset Zoom to 100% (Ctrl+0)"));

    let tb_zoom_in = ToolbarButton::new(IconKind::ZoomIn, "Zoom +", "Zoom In (Ctrl++)", &initial_theme);
    let tb_scroll = ToolbarButton::new(
        IconKind::Scroll,
        if cfg.continuous_scroll { "Scroll" } else { "Single" },
        "Toggle Continuous Scroll / Single Page",
        &initial_theme,
    );
    let tb_sidebar = ToolbarButton::new(
        IconKind::Sidebar,
        "Sidebar",
        "Toggle Sidebar (Ctrl+B)",
        &initial_theme,
    );
    let tb_paper = ToolbarButton::new(
        IconKind::Paper,
        cfg.paper_mode.short_label(),
        "Cycle Paper Mode (Original / Night / Sepia)",
        &initial_theme,
    );
    let tb_theme = ToolbarButton::new(
        IconKind::Theme,
        "Theme",
        "Next Studio Theme (24 Themes)",
        &initial_theme,
    );

    // Right-hand Okular Pro Tools
    let tb_browse = ToolbarButton::new(
        IconKind::Browse,
        "Browse",
        "Browse & Pan Document / Follow Links (Ctrl+1)",
        &initial_theme,
    );
    let tb_zoom_box = ToolbarButton::new(
        IconKind::ZoomBox,
        "Zoom Box",
        "Drag to Zoom Area / Right-Click Undo Zoom (Ctrl+2)",
        &initial_theme,
    );
    let tb_area = ToolbarButton::new(
        IconKind::AreaSelect,
        "Area",
        "Area Selection — Copy Text, Speak, or Save PNG (Ctrl+3)",
        &initial_theme,
    );
    let tb_text_sel = ToolbarButton::new(
        IconKind::TextSelect,
        "Text",
        "Text Selection — Highlight, Copy, Speak (Ctrl+4)",
        &initial_theme,
    );
    let tb_table_sel = ToolbarButton::new(
        IconKind::TableSelect,
        "Table",
        "Table Selection — Split/Merge Rows & Columns (Ctrl+5)",
        &initial_theme,
    );
    let tb_magnifier = ToolbarButton::new(
        IconKind::Magnifier,
        "Magnify",
        "10x Magnifier Loupe — Hold Left Mouse Button (Ctrl+6)",
        &initial_theme,
    );
    let tb_annotate = ToolbarButton::new(
        IconKind::Annotate,
        "Annotate",
        "Toggle Annotation Toolbar (F6)",
        &initial_theme,
    );

    let tb_spacer = GtkBox::new(Orientation::Horizontal, 0);
    tb_spacer.set_hexpand(true);

    toolbar.append(&tb_open.btn);
    toolbar.append(&Separator::new(Orientation::Vertical));
    toolbar.append(&tb_prev.btn);
    toolbar.append(&page_box);
    toolbar.append(&tb_next.btn);
    toolbar.append(&Separator::new(Orientation::Vertical));
    toolbar.append(&tb_find.btn);
    toolbar.append(&Separator::new(Orientation::Vertical));
    toolbar.append(&tb_zoom_out.btn);
    toolbar.append(&zoom_btn);
    toolbar.append(&tb_zoom_in.btn);
    toolbar.append(&Separator::new(Orientation::Vertical));
    toolbar.append(&tb_scroll.btn);
    toolbar.append(&tb_sidebar.btn);
    toolbar.append(&tb_paper.btn);
    toolbar.append(&tb_theme.btn);
    toolbar.append(&tb_spacer);
    toolbar.append(&Separator::new(Orientation::Vertical));
    toolbar.append(&tb_browse.btn);
    toolbar.append(&tb_zoom_box.btn);
    toolbar.append(&tb_area.btn);
    toolbar.append(&tb_text_sel.btn);
    toolbar.append(&tb_table_sel.btn);
    toolbar.append(&tb_magnifier.btn);
    toolbar.append(&tb_annotate.btn);

    // ── 2. Collapsible Search Bar (PDF + Markdown + Text) ───────────────────
    let search_bar = GtkBox::new(Orientation::Horizontal, 8);
    search_bar.add_css_class("search-bar");

    let search_pill = GtkBox::new(Orientation::Horizontal, 6);
    search_pill.add_css_class("search-pill");
    search_pill.set_hexpand(true);
    let ico_search_bar = CairoIcon::new(IconKind::Search, 15, initial_theme.muted_rgb());
    let search_entry = Entry::builder()
        .placeholder_text("Find in PDF, Markdown, or Text (English / עברית)...")
        .hexpand(true)
        .build();
    search_entry.add_css_class("studio-search");
    search_pill.append(&ico_search_bar.area);
    search_pill.append(&search_entry);

    let search_count_lbl = Label::new(Some(""));
    search_count_lbl.add_css_class("muted-lbl");
    search_count_lbl.set_width_request(76);

    let btn_find_prev = Button::with_label("Prev");
    btn_find_prev.add_css_class("search-nav-btn");
    let btn_find_next = Button::with_label("Next");
    btn_find_next.add_css_class("search-nav-btn");
    let btn_find_close = Button::with_label("✕");
    btn_find_close.add_css_class("search-nav-btn");

    search_bar.append(&search_pill);
    search_bar.append(&search_count_lbl);
    search_bar.append(&btn_find_prev);
    search_bar.append(&btn_find_next);
    search_bar.append(&btn_find_close);

    let search_revealer = Revealer::builder()
        .child(&search_bar)
        .reveal_child(false)
        .build();

    // ── 2B. Collapsible Annotation Toolbar (F6) ──────────────────────────────
    let annot_bar = GtkBox::new(Orientation::Horizontal, 5);
    annot_bar.add_css_class("annot-toolbar");

    let mut annot_tool_btns = Vec::new();
    for &tool in AnnotTool::ALL {
        let btn = Button::with_label(tool.label());
        btn.add_css_class("annot-btn");
        annot_bar.append(&btn);
        annot_tool_btns.push((tool, btn));
    }

    annot_bar.append(&Separator::new(Orientation::Vertical));

    let mut swatch_btns = Vec::new();
    for (idx, &(cname, color)) in AnnotColor::PRESETS.iter().enumerate() {
        let btn = Button::builder()
            .tooltip_text(format!("Color: {cname}"))
            .valign(Align::Center)
            .build();
        btn.add_css_class("color-swatch");
        btn.add_css_class(&format!("swatch-{idx}"));
        annot_bar.append(&btn);
        swatch_btns.push((color, btn));
    }

    annot_bar.append(&Separator::new(Orientation::Vertical));
    let stamp_dropdown = DropDown::from_strings(STAMP_PRESETS);
    stamp_dropdown.set_tooltip_text(Some("Select Stamp Label"));
    annot_bar.append(&stamp_dropdown);

    let annot_spacer = GtkBox::new(Orientation::Horizontal, 0);
    annot_spacer.set_hexpand(true);
    annot_bar.append(&annot_spacer);

    let btn_annot_undo = Button::with_label("Undo");
    btn_annot_undo.add_css_class("annot-btn");
    btn_annot_undo.set_tooltip_text(Some("Undo Last Annotation (Ctrl+Z)"));

    let btn_annot_clear = Button::with_label("Clear Page");
    btn_annot_clear.add_css_class("annot-btn");
    btn_annot_clear.set_tooltip_text(Some("Remove All Annotations on Current Page"));

    let save_hbox = GtkBox::new(Orientation::Horizontal, 5);
    let ico_save = CairoIcon::new(IconKind::Save, 14, initial_theme.text);
    save_hbox.append(&ico_save.area);
    save_hbox.append(&Label::new(Some("Save")));
    let btn_annot_save = Button::builder()
        .child(&save_hbox)
        .tooltip_text("Save Annotations directly to PDF or .okular (Ctrl+S)")
        .build();
    btn_annot_save.add_css_class("annot-btn");

    annot_bar.append(&btn_annot_undo);
    annot_bar.append(&btn_annot_clear);
    annot_bar.append(&btn_annot_save);

    let annot_revealer = Revealer::builder()
        .child(&annot_bar)
        .reveal_child(false)
        .build();

    // ── 3. Body: Draggable Paned Sidebar (Files / Outline) + Notebook ────────
    let body_paned = Paned::new(Orientation::Horizontal);
    body_paned.add_css_class("studio-paned");
    body_paned.set_wide_handle(true);
    body_paned.set_vexpand(true);

    let sidebar_box = GtkBox::new(Orientation::Vertical, 4);
    sidebar_box.set_size_request(120, -1);
    sidebar_box.set_hexpand(false);
    sidebar_box.set_visible(cfg.show_sidebar);
    sidebar_box.add_css_class("studio-sidebar");

    let sb_tabs_row = GtkBox::new(Orientation::Horizontal, 6);
    sb_tabs_row.set_margin_top(8);
    sb_tabs_row.set_margin_bottom(4);
    sb_tabs_row.set_margin_start(8);
    sb_tabs_row.set_margin_end(8);
    let btn_tab_files = Button::with_label("Files");
    btn_tab_files.set_hexpand(true);
    let btn_tab_outline = Button::with_label("Outline");
    btn_tab_outline.set_hexpand(true);
    sb_tabs_row.append(&btn_tab_files);
    sb_tabs_row.append(&btn_tab_outline);

    let sidebar_list = ListBox::new();
    sidebar_list.add_css_class("sidebar-list");
    sidebar_list.set_selection_mode(SelectionMode::Single);
    let sidebar_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .propagate_natural_width(false)
        .vexpand(true)
        .child(&sidebar_list)
        .build();

    sidebar_box.append(&sb_tabs_row);
    sidebar_box.append(&sidebar_scroll);

    let notebook = Notebook::builder()
        .scrollable(true)
        .hexpand(true)
        .vexpand(true)
        .build();
    notebook.add_css_class("studio-notebook");

    body_paned.set_start_child(Some(&sidebar_box));
    body_paned.set_resize_start_child(false);
    body_paned.set_shrink_start_child(true);
    body_paned.set_end_child(Some(&notebook));
    body_paned.set_position(cfg.sidebar_width.clamp(120, 480));

    // ── 4. Studio Status Bar ─────────────────────────────────────────────────
    let status_bar = GtkBox::new(Orientation::Horizontal, 8);
    status_bar.add_css_class("status-bar");
    let status_left = Label::new(Some("Ready — Open a PDF, .okular archive, Markdown (.md), or Text (.txt) file"));
    status_left.set_xalign(0.0);
    status_left.set_hexpand(true);
    status_left.set_ellipsize(pango::EllipsizeMode::Middle);

    let status_mode_pill = Label::new(Some("Studio Reader V3"));
    status_mode_pill.add_css_class("status-pill");
    let status_theme_pill = Label::new(Some(initial_theme.name));
    status_theme_pill.add_css_class("status-pill");
    let status_zoom_pill = Label::new(Some("100%"));
    status_zoom_pill.add_css_class("status-pill");

    status_bar.append(&status_left);
    status_bar.append(&status_mode_pill);
    status_bar.append(&status_theme_pill);
    status_bar.append(&status_zoom_pill);

    root.append(&toolbar);
    root.append(&search_revealer);
    root.append(&annot_revealer);
    root.append(&body_paned);
    root.append(&status_bar);
    window.set_child(Some(&root));

    let init_folder = cfg.last_folder.clone();
    let state = Rc::new(RefCell::new(AppState {
        cfg,
        next_tab_id: 1,
        next_annot_id: 1,
        sidebar_tab: SidebarTab::Files,
        tool_mode: ToolMode::Browse,
        annot_bar_open: false,
        annot_drawing_active: false,
        annot_tool: AnnotTool::Highlight,
        annot_color: AnnotColor::YELLOW,
        stamp_label: STAMP_PRESETS[0].to_string(),
        tabs: Vec::new(),
        welcome_present: false,
        sidebar_actions: Vec::new(),
        current_folder: init_folder,
        suppress_scroll_sync: false,
        css_provider,
        window: window.clone(),
        notebook: notebook.clone(),
        body_paned: body_paned.clone(),
        sidebar_box: sidebar_box.clone(),
        sidebar_list: sidebar_list.clone(),
        btn_tab_files: btn_tab_files.clone(),
        btn_tab_outline: btn_tab_outline.clone(),
        search_revealer: search_revealer.clone(),
        search_entry: search_entry.clone(),
        search_count_lbl: search_count_lbl.clone(),
        annot_revealer: annot_revealer.clone(),
        annot_tool_btns: annot_tool_btns.clone(),
        swatch_btns: swatch_btns.clone(),
        stamp_dropdown: stamp_dropdown.clone(),
        page_entry: page_entry.clone(),
        page_total_lbl: page_total_lbl.clone(),
        zoom_btn: zoom_btn.clone(),
        status_left,
        status_mode_pill,
        status_theme_pill,
        status_zoom_pill,
        tb_open: tb_open.clone(),
        tb_prev: tb_prev.clone(),
        tb_next: tb_next.clone(),
        tb_find: tb_find.clone(),
        tb_zoom_out: tb_zoom_out.clone(),
        tb_zoom_in: tb_zoom_in.clone(),
        tb_scroll: tb_scroll.clone(),
        tb_sidebar: tb_sidebar.clone(),
        tb_paper: tb_paper.clone(),
        tb_theme: tb_theme.clone(),
        tb_browse: tb_browse.clone(),
        tb_zoom_box: tb_zoom_box.clone(),
        tb_area: tb_area.clone(),
        tb_text_sel: tb_text_sel.clone(),
        tb_table_sel: tb_table_sel.clone(),
        tb_magnifier: tb_magnifier.clone(),
        tb_annotate: tb_annotate.clone(),
        ico_search_bar,
    }));

    apply_theme_to_ui(&state.borrow());
    add_welcome_tab(&state);
    rebuild_sidebar(&state);

    // Persist draggable sidebar divider width when user drags Paned separator
    {
        let st = Rc::clone(&state);
        body_paned.connect_position_notify(move |p| {
            let pos = p.position();
            let Ok(mut s) = st.try_borrow_mut() else {
                return;
            };
            if s.cfg.show_sidebar && (120..=520).contains(&pos) && pos != s.cfg.sidebar_width {
                s.cfg.sidebar_width = pos;
                s.cfg.save();
            }
        });
    }

    // ── Shared Actions ───────────────────────────────────────────────────────
    let toggle_sidebar_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let restore_paned = {
                let mut s = st.borrow_mut();
                s.cfg.show_sidebar = !s.cfg.show_sidebar;
                s.sidebar_box.set_visible(s.cfg.show_sidebar);
                s.cfg.save();
                if s.cfg.show_sidebar {
                    Some((s.body_paned.clone(), s.cfg.sidebar_width.clamp(120, 480)))
                } else {
                    None
                }
            };
            if let Some((paned, w)) = restore_paned {
                paned.set_position(w);
            }
            apply_theme_to_ui(&st.borrow());
        })
    };

    let toggle_scroll_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            {
                let mut s = st.borrow_mut();
                s.cfg.continuous_scroll = !s.cfg.continuous_scroll;
                let cont = s.cfg.continuous_scroll;
                for tab in &mut s.tabs {
                    let z = tab.zoom;
                    if let DocContent::Pdf(pdf) = &mut tab.content {
                        recompute_pdf_layout(pdf, z, cont);
                        pdf.queue_draw_all();
                    }
                }
                s.cfg.save();
            }
            apply_theme_to_ui(&st.borrow());
            sync_header_and_status(&st);
        })
    };

    let set_paper_fn: Rc<dyn Fn(PaperMode)> = {
        let st = Rc::clone(&state);
        Rc::new(move |mode: PaperMode| {
            {
                let mut s = st.borrow_mut();
                s.cfg.paper_mode = mode;
                s.cfg.save();
            }
            apply_theme_to_ui(&st.borrow());
            sync_header_and_status(&st);
        })
    };

    let set_theme_fn: Rc<dyn Fn(usize)> = {
        let st = Rc::clone(&state);
        Rc::new(move |idx: usize| {
            {
                let mut s = st.borrow_mut();
                s.cfg.theme_idx = idx % ALL_THEMES.len();
                s.cfg.save();
            }
            apply_theme_to_ui(&st.borrow());
            rebuild_sidebar(&st);
            sync_header_and_status(&st);
        })
    };

    let toggle_find_fn: Rc<dyn Fn(bool)> = {
        let st = Rc::clone(&state);
        Rc::new(move |force_open: bool| {
            let show = {
                let s = st.borrow();
                if force_open {
                    true
                } else {
                    !s.search_revealer.reveals_child()
                }
            };
            st.borrow().search_revealer.set_reveal_child(show);
            if show {
                st.borrow().search_entry.grab_focus();
            } else {
                st.borrow().search_entry.set_text("");
                run_search_on_active_tab(&st, "");
            }
            apply_theme_to_ui(&st.borrow());
        })
    };

    let close_active_tab_fn: Rc<dyn Fn()> = {
        let st = Rc::clone(&state);
        Rc::new(move || {
            let id = {
                let s = st.borrow();
                s.active_tab_vec_idx().map(|i| s.tabs[i].id)
            };
            if let Some(tid) = id {
                close_tab_by_id(&st, tid);
            }
        })
    };

    // ── Wire Toolbar Buttons ─────────────────────────────────────────────────
    {
        let st = Rc::clone(&state);
        tb_open.btn.connect_clicked(move |_| prompt_open_file(&st));
    }
    {
        let st = Rc::clone(&state);
        tb_prev.btn.connect_clicked(move |_| step_page(&st, -1));
    }
    {
        let st = Rc::clone(&state);
        tb_next.btn.connect_clicked(move |_| step_page(&st, 1));
    }
    {
        let st = Rc::clone(&state);
        page_entry.connect_activate(move |entry| {
            if let Ok(p) = entry.text().trim().parse::<usize>() {
                jump_to_pdf_page(&st, p.saturating_sub(1), true);
            }
        });
    }
    {
        let f = Rc::clone(&toggle_find_fn);
        tb_find.btn.connect_clicked(move |_| f(false));
    }
    {
        let st = Rc::clone(&state);
        tb_zoom_out
            .btn
            .connect_clicked(move |_| adjust_zoom(&st, -0.15));
    }
    {
        let st = Rc::clone(&state);
        zoom_btn.connect_clicked(move |_| set_active_zoom(&st, 1.0));
    }
    {
        let st = Rc::clone(&state);
        tb_zoom_in
            .btn
            .connect_clicked(move |_| adjust_zoom(&st, 0.15));
    }
    {
        let f = Rc::clone(&toggle_scroll_fn);
        tb_scroll.btn.connect_clicked(move |_| f());
    }
    {
        let f = Rc::clone(&toggle_sidebar_fn);
        tb_sidebar.btn.connect_clicked(move |_| f());
    }
    {
        let st = Rc::clone(&state);
        let f = Rc::clone(&set_paper_fn);
        tb_paper.btn.connect_clicked(move |_| {
            let next = st.borrow().cfg.paper_mode.next();
            f(next);
        });
    }
    {
        let st = Rc::clone(&state);
        let f = Rc::clone(&set_theme_fn);
        tb_theme.btn.connect_clicked(move |_| {
            let next = (st.borrow().cfg.theme_idx + 1) % ALL_THEMES.len();
            f(next);
        });
    }

    // ── Wire Okular Tool & Annotation Toolbar Buttons ────────────────────────
    {
        let st = Rc::clone(&state);
        tb_browse.btn.connect_clicked(move |_| set_tool_mode(&st, ToolMode::Browse));
    }
    {
        let st = Rc::clone(&state);
        tb_zoom_box.btn.connect_clicked(move |_| set_tool_mode(&st, ToolMode::Zoom));
    }
    {
        let st = Rc::clone(&state);
        tb_area.btn.connect_clicked(move |_| set_tool_mode(&st, ToolMode::AreaSelect));
    }
    {
        let st = Rc::clone(&state);
        tb_text_sel.btn.connect_clicked(move |_| set_tool_mode(&st, ToolMode::TextSelect));
    }
    {
        let st = Rc::clone(&state);
        tb_table_sel.btn.connect_clicked(move |_| set_tool_mode(&st, ToolMode::TableSelect));
    }
    {
        let st = Rc::clone(&state);
        tb_magnifier.btn.connect_clicked(move |_| set_tool_mode(&st, ToolMode::Magnifier));
    }
    {
        let st = Rc::clone(&state);
        tb_annotate.btn.connect_clicked(move |_| toggle_annot_bar(&st, None));
    }
    for (tool, btn) in &annot_tool_btns {
        let st = Rc::clone(&state);
        let t = *tool;
        btn.connect_clicked(move |_| set_annot_tool(&st, t));
    }
    for (c, btn) in &swatch_btns {
        let st = Rc::clone(&state);
        let col = *c;
        btn.connect_clicked(move |_| set_annot_color(&st, col));
    }
    {
        let st = Rc::clone(&state);
        stamp_dropdown.connect_selected_notify(move |dd| {
            let idx = dd.selected() as usize;
            if let Some(&preset) = STAMP_PRESETS.get(idx) {
                st.borrow_mut().stamp_label = preset.to_string();
            }
        });
    }
    {
        let st = Rc::clone(&state);
        btn_annot_undo.connect_clicked(move |_| undo_annotation(&st));
    }
    {
        let st = Rc::clone(&state);
        btn_annot_clear.connect_clicked(move |_| clear_page_annotations(&st));
    }
    {
        let st = Rc::clone(&state);
        btn_annot_save.connect_clicked(move |_| save_active_document(&st));
    }

    // ── Wire Search Bar ──────────────────────────────────────────────────────
    {
        let st = Rc::clone(&state);
        search_entry.connect_changed(move |e| {
            let q = e.text().to_string();
            run_search_on_active_tab(&st, &q);
        });
    }
    {
        let st = Rc::clone(&state);
        search_entry.connect_activate(move |_| step_search_match(&st, 1));
    }
    {
        let st = Rc::clone(&state);
        btn_find_prev
            .connect_clicked(move |_| step_search_match(&st, -1));
    }
    {
        let st = Rc::clone(&state);
        btn_find_next
            .connect_clicked(move |_| step_search_match(&st, 1));
    }
    {
        let f = Rc::clone(&toggle_find_fn);
        btn_find_close.connect_clicked(move |_| f(false));
    }

    // ── Wire Sidebar Tabs & Row Click ────────────────────────────────────────
    {
        let st = Rc::clone(&state);
        btn_tab_files.connect_clicked(move |_| {
            st.borrow_mut().sidebar_tab = SidebarTab::Files;
            rebuild_sidebar(&st);
        });
    }
    {
        let st = Rc::clone(&state);
        btn_tab_outline.connect_clicked(move |_| {
            st.borrow_mut().sidebar_tab = SidebarTab::Outline;
            rebuild_sidebar(&st);
        });
    }
    {
        let st = Rc::clone(&state);
        sidebar_list.connect_row_activated(move |_, row| {
            let idx = row.index();
            if idx < 0 {
                return;
            }
            let action = st.borrow().sidebar_actions.get(idx as usize).cloned();
            if let Some(act) = action {
                match act {
                    SidebarAction::OpenFile(p) => open_document(&st, p),
                    SidebarAction::JumpPdfPage(p) => jump_to_pdf_page(&st, p, true),
                    SidebarAction::JumpTextOffset(offset) => {
                        let s = st.borrow();
                        if let Some(t_idx) = s.active_tab_vec_idx() {
                            if let DocContent::Text(txt) = &s.tabs[t_idx].content {
                                let mut iter = txt.buffer.iter_at_offset(offset);
                                txt.view.scroll_to_iter(&mut iter, 0.05, true, 0.0, 0.08);
                            }
                        }
                    }
                }
            }
        });
    }

    // ── Wire Notebook Tab Switch ─────────────────────────────────────────────
    {
        let st = Rc::clone(&state);
        let switching = Rc::new(Cell::new(false));
        notebook.connect_switch_page(move |_, _, _| {
            if switching.get() {
                return;
            }
            switching.set(true);
            let st_idle = Rc::clone(&st);
            let sw_idle = Rc::clone(&switching);
            glib::idle_add_local_once(move || {
                sync_header_and_status(&st_idle);
                rebuild_sidebar(&st_idle);
                sw_idle.set(false);
            });
        });
    }

    // ── Drag & Drop Files onto Window ────────────────────────────────────────
    let drop_target = DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
    {
        let st = Rc::clone(&state);
        drop_target.connect_drop(move |_, value, _, _| {
            if let Ok(gfile) = value.get::<gio::File>() {
                if let Some(p) = gfile.path() {
                    if is_supported_doc(&p) {
                        open_document(&st, p);
                        return true;
                    }
                }
            }
            false
        });
    }
    window.add_controller(drop_target);

    // ── Native GTK 4 MenuBar (File, Edit, View, Go, Tools, Themes (24), Help) ─
    let menubar = gio::Menu::new();

    let file_menu = gio::Menu::new();
    file_menu.append(Some("Open File..."), Some("app.open_file"));
    file_menu.append(Some("Open Folder in Sidebar..."), Some("app.open_folder"));
    file_menu.append(Some("Save"), Some("app.save_doc"));
    file_menu.append(Some("Save As... (PDF / .okular)"), Some("app.save_doc_as"));
    file_menu.append(Some("Close Tab"), Some("app.close_tab"));
    file_menu.append(Some("Exit"), Some("app.quit"));
    menubar.append_submenu(Some("File"), &file_menu);

    let edit_menu = gio::Menu::new();
    edit_menu.append(Some("Find in Document..."), Some("app.find"));
    edit_menu.append(Some("Find Next"), Some("app.find_next"));
    edit_menu.append(Some("Find Previous"), Some("app.find_prev"));
    menubar.append_submenu(Some("Edit"), &edit_menu);

    let view_menu = gio::Menu::new();
    view_menu.append(Some("Toggle Sidebar"), Some("app.toggle_sidebar"));
    view_menu.append(
        Some("Toggle Continuous / Single Page"),
        Some("app.toggle_scroll"),
    );
    view_menu.append(Some("Zoom In"), Some("app.zoom_in"));
    view_menu.append(Some("Zoom Out"), Some("app.zoom_out"));
    view_menu.append(Some("Actual Size (100%)"), Some("app.zoom_reset"));
    view_menu.append(Some("Fit Page Width"), Some("app.fit_width"));

    let paper_menu = gio::Menu::new();
    paper_menu.append(Some("Original Paper"), Some("app.paper_original"));
    paper_menu.append(Some("Night Paper (Dark Mode)"), Some("app.paper_night"));
    paper_menu.append(Some("Warm Sepia Paper"), Some("app.paper_sepia"));
    view_menu.append_submenu(Some("Paper Reading Mode"), &paper_menu);
    menubar.append_submenu(Some("View"), &view_menu);

    let go_menu = gio::Menu::new();
    go_menu.append(Some("Previous Page"), Some("app.prev_page"));
    go_menu.append(Some("Next Page"), Some("app.next_page"));
    go_menu.append(Some("First Page"), Some("app.first_page"));
    go_menu.append(Some("Last Page"), Some("app.last_page"));
    go_menu.append(Some("Go to Page..."), Some("app.goto_page"));
    menubar.append_submenu(Some("Go"), &go_menu);

    let tools_menu = gio::Menu::new();
    tools_menu.append(Some("Browse"), Some("app.tool_browse"));
    tools_menu.append(Some("Zoom"), Some("app.tool_zoom"));
    tools_menu.append(Some("Area Selection"), Some("app.tool_area"));
    tools_menu.append(Some("Text Selection"), Some("app.tool_text"));
    tools_menu.append(Some("Table Selection"), Some("app.tool_table"));
    tools_menu.append(Some("Magnifier"), Some("app.tool_magnifier"));
    tools_menu.append(Some("Annotations"), Some("app.tool_annotations"));
    menubar.append_submenu(Some("Tools"), &tools_menu);

    let themes_menu = gio::Menu::new();
    for (i, th) in ALL_THEMES.iter().enumerate() {
        themes_menu.append(Some(th.name), Some(&format!("app.theme_{i}")));
    }
    menubar.append_submenu(Some(&format!("Themes ({})", ALL_THEMES.len())), &themes_menu);

    let help_menu = gio::Menu::new();
    help_menu.append(Some("About Studio Reader V3"), Some("app.about"));
    menubar.append_submenu(Some("Help"), &help_menu);

    app.set_menubar(Some(&menubar));

    let register = |name: &str, accel: Option<&str>, cb: Box<dyn Fn() + 'static>| {
        let act = gio::SimpleAction::new(name, None);
        act.connect_activate(move |_, _| cb());
        app.add_action(&act);
        if let Some(acc) = accel {
            app.set_accels_for_action(&format!("app.{name}"), &[acc]);
        }
    };

    {
        let st = Rc::clone(&state);
        register("open_file", Some("<Primary>o"), Box::new(move || prompt_open_file(&st)));
    }
    {
        let st = Rc::clone(&state);
        register(
            "open_folder",
            Some("<Primary><Shift>o"),
            Box::new(move || prompt_open_folder(&st)),
        );
    }
    {
        let st = Rc::clone(&state);
        register("save_doc", Some("<Primary>s"), Box::new(move || save_active_document(&st)));
    }
    {
        let st = Rc::clone(&state);
        register(
            "save_doc_as",
            Some("<Primary><Shift>s"),
            Box::new(move || save_active_document_as(&st)),
        );
    }
    {
        let st = Rc::clone(&state);
        register("tool_browse", Some("<Primary>1"), Box::new(move || set_tool_mode(&st, ToolMode::Browse)));
    }
    {
        let st = Rc::clone(&state);
        register("tool_zoom", Some("<Primary>2"), Box::new(move || set_tool_mode(&st, ToolMode::Zoom)));
    }
    {
        let st = Rc::clone(&state);
        register("tool_area", Some("<Primary>3"), Box::new(move || set_tool_mode(&st, ToolMode::AreaSelect)));
    }
    {
        let st = Rc::clone(&state);
        register("tool_text", Some("<Primary>4"), Box::new(move || set_tool_mode(&st, ToolMode::TextSelect)));
    }
    {
        let st = Rc::clone(&state);
        register("tool_table", Some("<Primary>5"), Box::new(move || set_tool_mode(&st, ToolMode::TableSelect)));
    }
    {
        let st = Rc::clone(&state);
        register("tool_magnifier", Some("<Primary>6"), Box::new(move || set_tool_mode(&st, ToolMode::Magnifier)));
    }
    {
        let st = Rc::clone(&state);
        register("tool_annotations", Some("F6"), Box::new(move || toggle_annot_bar(&st, None)));
    }
    {
        let f = Rc::clone(&close_active_tab_fn);
        register("close_tab", Some("<Primary>w"), Box::new(move || f()));
    }
    {
        let win = window.clone();
        register("quit", Some("<Primary>q"), Box::new(move || win.close()));
    }
    {
        let f = Rc::clone(&toggle_find_fn);
        register("find", Some("<Primary>f"), Box::new(move || f(true)));
    }
    {
        let st = Rc::clone(&state);
        register("find_next", Some("F3"), Box::new(move || step_search_match(&st, 1)));
    }
    {
        let st = Rc::clone(&state);
        register(
            "find_prev",
            Some("<Shift>F3"),
            Box::new(move || step_search_match(&st, -1)),
        );
    }
    {
        let f = Rc::clone(&toggle_sidebar_fn);
        register("toggle_sidebar", Some("<Primary>b"), Box::new(move || f()));
    }
    {
        let f = Rc::clone(&toggle_scroll_fn);
        register("toggle_scroll", None, Box::new(move || f()));
    }
    {
        let st = Rc::clone(&state);
        register("zoom_in", Some("<Primary>plus"), Box::new(move || adjust_zoom(&st, 0.15)));
    }
    {
        let st = Rc::clone(&state);
        register("zoom_out", Some("<Primary>minus"), Box::new(move || adjust_zoom(&st, -0.15)));
    }
    {
        let st = Rc::clone(&state);
        register(
            "zoom_reset",
            Some("<Primary>0"),
            Box::new(move || set_active_zoom(&st, 1.0)),
        );
    }
    {
        let st = Rc::clone(&state);
        register("fit_width", None, Box::new(move || fit_width_zoom(&st)));
    }
    {
        let f = Rc::clone(&set_paper_fn);
        register("paper_original", None, Box::new(move || f(PaperMode::Original)));
    }
    {
        let f = Rc::clone(&set_paper_fn);
        register("paper_night", None, Box::new(move || f(PaperMode::Night)));
    }
    {
        let f = Rc::clone(&set_paper_fn);
        register("paper_sepia", None, Box::new(move || f(PaperMode::Sepia)));
    }
    {
        let st = Rc::clone(&state);
        register("prev_page", None, Box::new(move || step_page(&st, -1)));
    }
    {
        let st = Rc::clone(&state);
        register("next_page", None, Box::new(move || step_page(&st, 1)));
    }
    {
        let st = Rc::clone(&state);
        register("first_page", None, Box::new(move || jump_to_pdf_page(&st, 0, true)));
    }
    {
        let st = Rc::clone(&state);
        register(
            "last_page",
            None,
            Box::new(move || {
                let last = {
                    let s = st.borrow();
                    s.active_tab_vec_idx().and_then(|i| match &s.tabs[i].content {
                        DocContent::Pdf(pdf) => Some(pdf.total_pages.saturating_sub(1)),
                        _ => None,
                    })
                };
                if let Some(p) = last {
                    jump_to_pdf_page(&st, p, true);
                }
            }),
        );
    }
    {
        let pe = page_entry.clone();
        register(
            "goto_page",
            Some("<Primary>g"),
            Box::new(move || {
                pe.grab_focus();
                pe.select_region(0, -1);
            }),
        );
    }
    for i in 0..ALL_THEMES.len() {
        let f = Rc::clone(&set_theme_fn);
        register(&format!("theme_{i}"), None, Box::new(move || f(i)));
    }
    {
        let win = window.clone();
        register("about", Some("F1"), Box::new(move || show_about_dialog(&win)));
    }

    // Extra keyboard keys (Escape, Ctrl+=, Ctrl+Z undo, Ctrl+C copy selection, PageUp/Down)
    let key_ctrl = EventControllerKey::new();
    {
        let st = Rc::clone(&state);
        let f_find = Rc::clone(&toggle_find_fn);
        key_ctrl.connect_key_pressed(move |_, key, _, mods| {
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            if key == gdk::Key::Escape {
                if st.borrow().search_revealer.reveals_child() {
                    f_find(false);
                    return glib::Propagation::Stop;
                }
                let had_overlay = {
                    let mut s = st.borrow_mut();
                    if let Some(i) = s.active_tab_vec_idx() {
                        if let DocContent::Pdf(pdf) = &mut s.tabs[i].content {
                            let had = pdf.drag_start.is_some()
                                || pdf.text_sel.is_some()
                                || pdf.table_box.is_some()
                                || !pdf.polygon_pts.1.is_empty();
                            pdf.clear_temp_overlays();
                            pdf.queue_draw_all();
                            had
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                };
                if had_overlay {
                    return glib::Propagation::Stop;
                }
            }
            if ctrl && (key == gdk::Key::z || key == gdk::Key::Z) {
                undo_annotation(&st);
                return glib::Propagation::Stop;
            }
            if ctrl && (key == gdk::Key::c || key == gdk::Key::C) {
                let copy_payload = {
                    let s = st.borrow();
                    s.active_tab_vec_idx().and_then(|i| match &s.tabs[i].content {
                        DocContent::Pdf(pdf) => {
                            if let Some((_, txt, _)) = &pdf.text_sel {
                                if !txt.is_empty() {
                                    return Some((txt.clone(), "Copied selected text to clipboard"));
                                }
                            }
                            if let Some(tb) = &pdf.table_box {
                                let tsv = pdf.doc.extract_table(
                                    tb.page_index,
                                    tb.rect.x,
                                    tb.rect.y,
                                    tb.rect.w,
                                    tb.rect.h,
                                    &tb.row_ys,
                                    &tb.col_xs,
                                    false,
                                );
                                if !tsv.is_empty() {
                                    return Some((tsv, "Copied TSV table to clipboard"));
                                }
                            }
                            None
                        }
                        DocContent::Text(_) => None,
                    })
                };
                if let Some((txt, msg)) = copy_payload {
                    copy_text_to_clipboard(&st, &txt, msg);
                    return glib::Propagation::Stop;
                }
            }
            if ctrl && key == gdk::Key::equal {
                adjust_zoom(&st, 0.15);
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::Page_Down {
                step_page(&st, 1);
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::Page_Up {
                step_page(&st, -1);
                return glib::Propagation::Stop;
            }
            if !st.borrow().cfg.continuous_scroll {
                if key == gdk::Key::Right {
                    step_page(&st, 1);
                    return glib::Propagation::Stop;
                }
                if key == gdk::Key::Left {
                    step_page(&st, -1);
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(key_ctrl);

    // Open any files passed via command-line arguments
    for arg in std::env::args().skip(1) {
        let p = PathBuf::from(arg);
        if p.is_file() && is_supported_doc(&p) {
            open_document(&state, p);
        }
    }

    window.present();
}

fn main() -> glib::ExitCode {
    let app = Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(build_ui);
    let empty: [&str; 0] = [];
    app.run_with_args(&empty)
}
