// ============================================================================
// pdfium.rs — Safe Dynamic FFI Wrapper for Google PDFium (`libpdfium.so`)
//   • Zero external system dependencies (bundles cleanly into Flatpak /app/lib)
//   • Memory-backed loading (`FPDF_LoadMemDocument`) -> 100% Hebrew/Unicode safe
//   • Direct BGRA rendering into Cairo ImageSurface + Night / Sepia paper filters
//   • Full UTF-16 PDF Text Search with exact page-point highlight rectangles
//   • Recursive PDF Table of Contents (Bookmarks) extraction
// ============================================================================

use std::ffi::{c_char, c_double, c_float, c_int, c_uint, c_ulong, c_void};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gtk::cairo::{Format, ImageSurface};
use libloading::Library;

use crate::annotations::{AnnotGeometry, AnnotTool, Annotation};

const FPDF_ANNOT: c_int = 0x01;
const FPDF_LCD_TEXT: c_int = 0x02;
const FPDF_BITMAP_BGRA: c_int = 4;
/// Convert 72-DPI PDF points to standard 96-DPI desktop screen pixels (4/3)
/// so 100% zoom matches natural full-size reading width.
const PDF_TO_SCREEN_DPI: f64 = 96.0 / 72.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PaperMode {
    Original,
    Night,
    Sepia,
}

impl PaperMode {
    pub fn next(self) -> Self {
        match self {
            Self::Original => Self::Night,
            Self::Night => Self::Sepia,
            Self::Sepia => Self::Original,
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Original => "Paper",
            Self::Night => "Night",
            Self::Sepia => "Sepia",
        }
    }

    pub fn full_label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Night => "Night Paper",
            Self::Sepia => "Warm Sepia",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PdfSearchRect {
    /// Top-down PDF point coordinates on the page
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug)]
pub struct PdfSearchHit {
    pub page_index: usize,
    pub rects: Vec<PdfSearchRect>,
}

#[derive(Clone, Debug)]
pub struct PdfBookmark {
    pub title: String,
    pub page_index: usize,
    pub depth: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfLinkTarget {
    Page(usize),
    Uri(String),
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FsRectF {
    left: c_float,
    top: c_float,
    right: c_float,
    bottom: c_float,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FsPointF {
    x: c_float,
    y: c_float,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FsQuadPointsF {
    x1: c_float,
    y1: c_float,
    x2: c_float,
    y2: c_float,
    x3: c_float,
    y3: c_float,
    x4: c_float,
    y4: c_float,
}

#[repr(C)]
struct FpdfFileWrite {
    version: c_int,
    write_block: unsafe extern "C" fn(*mut FpdfFileWrite, *const c_void, c_ulong) -> c_int,
    buf: *mut Vec<u8>,
}

unsafe extern "C" fn pdfium_write_block(
    p_this: *mut FpdfFileWrite,
    p_data: *const c_void,
    size: c_ulong,
) -> c_int {
    if p_this.is_null() || p_data.is_null() {
        return 0;
    }
    let slice = std::slice::from_raw_parts(p_data as *const u8, size as usize);
    let vec_ref = &mut *(*p_this).buf;
    vec_ref.extend_from_slice(slice);
    1
}

type FnInitLibrary = unsafe extern "C" fn();
type FnLoadMemDocument = unsafe extern "C" fn(*const c_void, c_int, *const c_char) -> *mut c_void;
type FnCloseDocument = unsafe extern "C" fn(*mut c_void);
type FnGetPageCount = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnLoadPage = unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void;
type FnClosePage = unsafe extern "C" fn(*mut c_void);
type FnGetPageDimF = unsafe extern "C" fn(*mut c_void) -> c_float;
type FnBitmapCreateEx =
    unsafe extern "C" fn(c_int, c_int, c_int, *mut c_void, c_int) -> *mut c_void;
type FnBitmapFillRect =
    unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_ulong) -> c_int;
type FnBitmapDestroy = unsafe extern "C" fn(*mut c_void);
type FnRenderPageBitmap =
    unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int, c_int, c_int, c_int, c_int);
type FnTextLoadPage = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnTextClosePage = unsafe extern "C" fn(*mut c_void);
type FnTextFindStart =
    unsafe extern "C" fn(*mut c_void, *const u16, c_ulong, c_int) -> *mut c_void;
type FnTextFindNext = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnTextFindClose = unsafe extern "C" fn(*mut c_void);
type FnTextGetSchResultIndex = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnTextGetSchCount = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnTextCountRects = unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int;
type FnTextGetRect = unsafe extern "C" fn(
    *mut c_void,
    c_int,
    *mut c_double,
    *mut c_double,
    *mut c_double,
    *mut c_double,
) -> c_int;
type FnBookmarkFirstChild = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type FnBookmarkNextSibling = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type FnBookmarkGetTitle = unsafe extern "C" fn(*mut c_void, *mut c_void, c_ulong) -> c_ulong;
type FnBookmarkGetDest = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type FnDestGetPageIndex = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
type FnTextCountChars = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnTextGetCharBox = unsafe extern "C" fn(
    *mut c_void,
    c_int,
    *mut c_double,
    *mut c_double,
    *mut c_double,
    *mut c_double,
) -> c_int;
type FnTextGetCharIndexAtPos =
    unsafe extern "C" fn(*mut c_void, c_double, c_double, c_double, c_double) -> c_int;
type FnTextGetText = unsafe extern "C" fn(*mut c_void, c_int, c_int, *mut u16) -> c_int;
type FnTextGetBoundedText = unsafe extern "C" fn(
    *mut c_void,
    c_double,
    c_double,
    c_double,
    c_double,
    *mut u16,
    c_int,
) -> c_int;
type FnLinkGetLinkAtPoint = unsafe extern "C" fn(*mut c_void, c_double, c_double) -> *mut c_void;
type FnLinkGetDest = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type FnLinkGetAction = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnActionGetType = unsafe extern "C" fn(*mut c_void) -> c_ulong;
type FnActionGetDest = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
type FnActionGetURIPath =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_char, c_ulong) -> c_ulong;
type FnPageCreateAnnot = unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void;
type FnPageCloseAnnot = unsafe extern "C" fn(*mut c_void);
type FnPageGetAnnotCount = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnAnnotSetRect = unsafe extern "C" fn(*mut c_void, *const FsRectF) -> c_int;
type FnAnnotSetColor =
    unsafe extern "C" fn(*mut c_void, c_int, c_uint, c_uint, c_uint, c_uint) -> c_int;
type FnAnnotSetBorder = unsafe extern "C" fn(*mut c_void, c_float, c_float, c_float) -> c_int;
type FnAnnotSetFlags = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnAnnotSetStringValue =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const u16) -> c_int;
type FnAnnotAppendAttachmentPoints =
    unsafe extern "C" fn(*mut c_void, *const FsQuadPointsF) -> c_int;
type FnAnnotAddInkStroke = unsafe extern "C" fn(*mut c_void, *const FsPointF, usize) -> c_int;
type FnSaveAsCopy = unsafe extern "C" fn(*mut c_void, *mut FpdfFileWrite, c_ulong) -> c_int;

struct PdfiumApi {
    _lib: Library,
    load_mem_doc: FnLoadMemDocument,
    close_doc: FnCloseDocument,
    get_page_count: FnGetPageCount,
    load_page: FnLoadPage,
    close_page: FnClosePage,
    get_page_width_f: FnGetPageDimF,
    get_page_height_f: FnGetPageDimF,
    bitmap_create_ex: FnBitmapCreateEx,
    bitmap_fill_rect: FnBitmapFillRect,
    bitmap_destroy: FnBitmapDestroy,
    render_page_bitmap: FnRenderPageBitmap,
    text_load_page: FnTextLoadPage,
    text_close_page: FnTextClosePage,
    text_find_start: FnTextFindStart,
    text_find_next: FnTextFindNext,
    text_find_close: FnTextFindClose,
    text_get_sch_result_index: FnTextGetSchResultIndex,
    text_get_sch_count: FnTextGetSchCount,
    text_count_rects: FnTextCountRects,
    text_get_rect: FnTextGetRect,
    bm_first_child: FnBookmarkFirstChild,
    bm_next_sibling: FnBookmarkNextSibling,
    bm_get_title: FnBookmarkGetTitle,
    bm_get_dest: FnBookmarkGetDest,
    dest_get_page_index: FnDestGetPageIndex,
    text_count_chars: FnTextCountChars,
    text_get_char_box: FnTextGetCharBox,
    text_get_char_index_at_pos: FnTextGetCharIndexAtPos,
    text_get_text: FnTextGetText,
    text_get_bounded_text: FnTextGetBoundedText,
    link_get_at_point: FnLinkGetLinkAtPoint,
    link_get_dest: FnLinkGetDest,
    link_get_action: FnLinkGetAction,
    action_get_type: FnActionGetType,
    action_get_dest: FnActionGetDest,
    action_get_uri_path: FnActionGetURIPath,
    page_create_annot: FnPageCreateAnnot,
    page_close_annot: FnPageCloseAnnot,
    #[cfg_attr(not(test), allow(dead_code))]
    page_get_annot_count: FnPageGetAnnotCount,
    annot_set_rect: FnAnnotSetRect,
    annot_set_color: FnAnnotSetColor,
    annot_set_border: FnAnnotSetBorder,
    annot_set_flags: FnAnnotSetFlags,
    annot_set_string_value: FnAnnotSetStringValue,
    annot_append_attachment_points: FnAnnotAppendAttachmentPoints,
    annot_add_ink_stroke: FnAnnotAddInkStroke,
    save_as_copy: FnSaveAsCopy,
}

unsafe impl Sync for PdfiumApi {}
unsafe impl Send for PdfiumApi {}

static PDFIUM: OnceLock<Result<PdfiumApi, String>> = OnceLock::new();

fn candidate_pdfium_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join("../lib/libpdfium.so"));
            paths.push(dir.join("libpdfium.so"));
            paths.push(dir.join("../../lib/libpdfium.so"));
        }
    }
    paths.push(PathBuf::from("/app/lib/libpdfium.so"));
    paths.push(PathBuf::from("lib/libpdfium.so"));
    paths.push(PathBuf::from("libpdfium.so"));
    paths
}

fn pdfium() -> Result<&'static PdfiumApi, String> {
    PDFIUM
        .get_or_init(|| unsafe {
            let mut loaded: Option<Library> = None;
            let mut last_err = String::new();
            for p in candidate_pdfium_paths() {
                match Library::new(&p) {
                    Ok(lib) => {
                        loaded = Some(lib);
                        break;
                    }
                    Err(e) => {
                        last_err = format!("{}: {}", p.display(), e);
                    }
                }
            }
            let lib = loaded.ok_or_else(|| format!("Could not load libpdfium.so ({last_err})"))?;

            macro_rules! sym {
                ($name:literal, $ty:ty) => {
                    *lib.get::<$ty>($name)
                        .map_err(|e| format!("Missing PDFium symbol: {e}"))?
                };
            }

            let init: FnInitLibrary = sym!(b"FPDF_InitLibrary\0", FnInitLibrary);
            init();

            Ok(PdfiumApi {
                load_mem_doc: sym!(b"FPDF_LoadMemDocument\0", FnLoadMemDocument),
                close_doc: sym!(b"FPDF_CloseDocument\0", FnCloseDocument),
                get_page_count: sym!(b"FPDF_GetPageCount\0", FnGetPageCount),
                load_page: sym!(b"FPDF_LoadPage\0", FnLoadPage),
                close_page: sym!(b"FPDF_ClosePage\0", FnClosePage),
                get_page_width_f: sym!(b"FPDF_GetPageWidthF\0", FnGetPageDimF),
                get_page_height_f: sym!(b"FPDF_GetPageHeightF\0", FnGetPageDimF),
                bitmap_create_ex: sym!(b"FPDFBitmap_CreateEx\0", FnBitmapCreateEx),
                bitmap_fill_rect: sym!(b"FPDFBitmap_FillRect\0", FnBitmapFillRect),
                bitmap_destroy: sym!(b"FPDFBitmap_Destroy\0", FnBitmapDestroy),
                render_page_bitmap: sym!(b"FPDF_RenderPageBitmap\0", FnRenderPageBitmap),
                text_load_page: sym!(b"FPDFText_LoadPage\0", FnTextLoadPage),
                text_close_page: sym!(b"FPDFText_ClosePage\0", FnTextClosePage),
                text_find_start: sym!(b"FPDFText_FindStart\0", FnTextFindStart),
                text_find_next: sym!(b"FPDFText_FindNext\0", FnTextFindNext),
                text_find_close: sym!(b"FPDFText_FindClose\0", FnTextFindClose),
                text_get_sch_result_index: sym!(
                    b"FPDFText_GetSchResultIndex\0",
                    FnTextGetSchResultIndex
                ),
                text_get_sch_count: sym!(b"FPDFText_GetSchCount\0", FnTextGetSchCount),
                text_count_rects: sym!(b"FPDFText_CountRects\0", FnTextCountRects),
                text_get_rect: sym!(b"FPDFText_GetRect\0", FnTextGetRect),
                bm_first_child: sym!(b"FPDFBookmark_GetFirstChild\0", FnBookmarkFirstChild),
                bm_next_sibling: sym!(b"FPDFBookmark_GetNextSibling\0", FnBookmarkNextSibling),
                bm_get_title: sym!(b"FPDFBookmark_GetTitle\0", FnBookmarkGetTitle),
                bm_get_dest: sym!(b"FPDFBookmark_GetDest\0", FnBookmarkGetDest),
                dest_get_page_index: sym!(b"FPDFDest_GetDestPageIndex\0", FnDestGetPageIndex),
                text_count_chars: sym!(b"FPDFText_CountChars\0", FnTextCountChars),
                text_get_char_box: sym!(b"FPDFText_GetCharBox\0", FnTextGetCharBox),
                text_get_char_index_at_pos: sym!(
                    b"FPDFText_GetCharIndexAtPos\0",
                    FnTextGetCharIndexAtPos
                ),
                text_get_text: sym!(b"FPDFText_GetText\0", FnTextGetText),
                text_get_bounded_text: sym!(b"FPDFText_GetBoundedText\0", FnTextGetBoundedText),
                link_get_at_point: sym!(b"FPDFLink_GetLinkAtPoint\0", FnLinkGetLinkAtPoint),
                link_get_dest: sym!(b"FPDFLink_GetDest\0", FnLinkGetDest),
                link_get_action: sym!(b"FPDFLink_GetAction\0", FnLinkGetAction),
                action_get_type: sym!(b"FPDFAction_GetType\0", FnActionGetType),
                action_get_dest: sym!(b"FPDFAction_GetDest\0", FnActionGetDest),
                action_get_uri_path: sym!(b"FPDFAction_GetURIPath\0", FnActionGetURIPath),
                page_create_annot: sym!(b"FPDFPage_CreateAnnot\0", FnPageCreateAnnot),
                page_close_annot: sym!(b"FPDFPage_CloseAnnot\0", FnPageCloseAnnot),
                page_get_annot_count: sym!(b"FPDFPage_GetAnnotCount\0", FnPageGetAnnotCount),
                annot_set_rect: sym!(b"FPDFAnnot_SetRect\0", FnAnnotSetRect),
                annot_set_color: sym!(b"FPDFAnnot_SetColor\0", FnAnnotSetColor),
                annot_set_border: sym!(b"FPDFAnnot_SetBorder\0", FnAnnotSetBorder),
                annot_set_flags: sym!(b"FPDFAnnot_SetFlags\0", FnAnnotSetFlags),
                annot_set_string_value: sym!(b"FPDFAnnot_SetStringValue\0", FnAnnotSetStringValue),
                annot_append_attachment_points: sym!(
                    b"FPDFAnnot_AppendAttachmentPoints\0",
                    FnAnnotAppendAttachmentPoints
                ),
                annot_add_ink_stroke: sym!(b"FPDFAnnot_AddInkStroke\0", FnAnnotAddInkStroke),
                save_as_copy: sym!(b"FPDF_SaveAsCopy\0", FnSaveAsCopy),
                _lib: lib,
            })
        })
        .as_ref()
        .map_err(|e| e.clone())
}

pub struct PdfDocument {
    /// Kept alive for the full lifetime of `doc_handle` (required by `FPDF_LoadMemDocument`).
    _bytes: Box<[u8]>,
    doc_handle: *mut c_void,
    page_sizes: Vec<(f64, f64)>,
}

impl Drop for PdfDocument {
    fn drop(&mut self) {
        if !self.doc_handle.is_null() {
            if let Ok(api) = pdfium() {
                unsafe {
                    (api.close_doc)(self.doc_handle);
                }
            }
            self.doc_handle = std::ptr::null_mut();
        }
    }
}

impl PdfDocument {
    pub fn open(path: &Path) -> Result<Self, String> {
        let raw = fs::read(path).map_err(|e| format!("Failed to read PDF: {e}"))?;
        Self::open_bytes(raw)
    }

    pub fn open_bytes(raw: Vec<u8>) -> Result<Self, String> {
        let api = pdfium()?;
        if raw.is_empty() {
            return Err("Empty PDF file".to_string());
        }
        let bytes = raw.into_boxed_slice();
        let handle = unsafe {
            (api.load_mem_doc)(
                bytes.as_ptr() as *const c_void,
                bytes.len() as c_int,
                std::ptr::null(),
            )
        };
        if handle.is_null() {
            return Err("PDFium could not parse this PDF document".to_string());
        }

        let count = unsafe { (api.get_page_count)(handle) }.max(0) as usize;
        let mut page_sizes = Vec::with_capacity(count);
        for i in 0..count {
            unsafe {
                let page = (api.load_page)(handle, i as c_int);
                if !page.is_null() {
                    let w = ((api.get_page_width_f)(page) as f64 * PDF_TO_SCREEN_DPI).max(120.0);
                    let h = ((api.get_page_height_f)(page) as f64 * PDF_TO_SCREEN_DPI).max(120.0);
                    page_sizes.push((w, h));
                    (api.close_page)(page);
                } else {
                    page_sizes.push((595.0 * PDF_TO_SCREEN_DPI, 842.0 * PDF_TO_SCREEN_DPI));
                }
            }
        }

        Ok(Self {
            _bytes: bytes,
            doc_handle: handle,
            page_sizes,
        })
    }

    pub fn page_count(&self) -> usize {
        self.page_sizes.len()
    }

    pub fn page_size(&self, index: usize) -> (f64, f64) {
        self.page_sizes.get(index).copied().unwrap_or((595.0, 842.0))
    }

    pub fn raw_bytes(&self) -> &[u8] {
        &self._bytes
    }

    #[cfg(test)]
    pub fn page_annot_count(&self, page_idx: usize) -> usize {
        let Ok(api) = pdfium() else {
            return 0;
        };
        unsafe {
            let page = (api.load_page)(self.doc_handle, page_idx as c_int);
            if page.is_null() {
                return 0;
            }
            let c = (api.page_get_annot_count)(page).max(0) as usize;
            (api.close_page)(page);
            c
        }
    }

    /// Renders page `index` at pixel scale `scale` into a Cairo `ImageSurface` (`ARgb32`).
    pub fn render_page_surface(
        &self,
        index: usize,
        scale: f64,
        paper_mode: PaperMode,
    ) -> Option<ImageSurface> {
        let api = pdfium().ok()?;
        let (pw, ph) = self.page_size(index);

        // Clamp max pixel edge to keep memory bounded even at 350% zoom on huge posters
        let mut eff_scale = scale.clamp(0.35, 4.5);
        let max_dim = 3600.0;
        if pw * eff_scale > max_dim {
            eff_scale = max_dim / pw;
        }
        if ph * eff_scale > max_dim {
            eff_scale = max_dim / ph;
        }

        let px_w = (pw * eff_scale).round().max(16.0) as i32;
        let px_h = (ph * eff_scale).round().max(16.0) as i32;
        let stride = px_w * 4;
        let mut pixels = vec![0xFFu8; (stride * px_h) as usize];

        unsafe {
            let page = (api.load_page)(self.doc_handle, index as c_int);
            if page.is_null() {
                return None;
            }
            let bitmap = (api.bitmap_create_ex)(
                px_w,
                px_h,
                FPDF_BITMAP_BGRA,
                pixels.as_mut_ptr() as *mut c_void,
                stride,
            );
            if !bitmap.is_null() {
                (api.bitmap_fill_rect)(bitmap, 0, 0, px_w, px_h, 0xFFFF_FFFF);
                (api.render_page_bitmap)(
                    bitmap,
                    page,
                    0,
                    0,
                    px_w,
                    px_h,
                    0,
                    FPDF_ANNOT | FPDF_LCD_TEXT,
                );
                (api.bitmap_destroy)(bitmap);
            }
            (api.close_page)(page);
        }

        apply_paper_filter(&mut pixels, paper_mode);

        ImageSurface::create_for_data(pixels, Format::ARgb32, px_w, px_h, stride).ok()
    }

    /// Searches all pages case-insensitively for `query`, returning exact highlight rectangles.
    pub fn search_all_pages(&self, query: &str) -> Vec<PdfSearchHit> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let Ok(api) = pdfium() else {
            return Vec::new();
        };

        let mut utf16: Vec<u16> = q.encode_utf16().collect();
        utf16.push(0);

        let mut hits = Vec::new();
        for page_idx in 0..self.page_count() {
            let (_pw, ph_screen) = self.page_size(page_idx);
            let ph_pts = ph_screen / PDF_TO_SCREEN_DPI;
            unsafe {
                let page = (api.load_page)(self.doc_handle, page_idx as c_int);
                if page.is_null() {
                    continue;
                }
                let text_page = (api.text_load_page)(page);
                if !text_page.is_null() {
                    let find_handle = (api.text_find_start)(text_page, utf16.as_ptr(), 0, 0);
                    if !find_handle.is_null() {
                        while (api.text_find_next)(find_handle) != 0 {
                            let start = (api.text_get_sch_result_index)(find_handle);
                            let count = (api.text_get_sch_count)(find_handle);
                            let n_rects = (api.text_count_rects)(text_page, start, count);
                            let mut rects = Vec::new();
                            for r in 0..n_rects {
                                let (mut l, mut t, mut ri, mut b) = (0.0, 0.0, 0.0, 0.0);
                                if (api.text_get_rect)(
                                    text_page, r, &mut l, &mut t, &mut ri, &mut b,
                                ) != 0
                                {
                                    // PDFium Y is bottom-up in 72-DPI points; convert to top-down 96-DPI coords
                                    let top_y = (ph_pts - t).max(0.0) * PDF_TO_SCREEN_DPI;
                                    let bot_y = (ph_pts - b).max(0.0) * PDF_TO_SCREEN_DPI;
                                    let x0 = l.min(ri) * PDF_TO_SCREEN_DPI;
                                    let w0 = (ri - l).abs() * PDF_TO_SCREEN_DPI;
                                    rects.push(PdfSearchRect {
                                        x: x0,
                                        y: top_y,
                                        w: w0.max(2.0),
                                        h: (bot_y - top_y).abs().max(2.0),
                                    });
                                }
                            }
                            if !rects.is_empty() {
                                hits.push(PdfSearchHit {
                                    page_index: page_idx,
                                    rects,
                                });
                            }
                            if hits.len() >= 400 {
                                break;
                            }
                        }
                        (api.text_find_close)(find_handle);
                    }
                    (api.text_close_page)(text_page);
                }
                (api.close_page)(page);
            }
            if hits.len() >= 400 {
                break;
            }
        }
        hits
    }

    /// Extracts PDF Table of Contents (Bookmarks) recursively.
    pub fn extract_outline(&self) -> Vec<PdfBookmark> {
        let Ok(api) = pdfium() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        self.walk_bookmarks(api, std::ptr::null_mut(), 0, &mut out);
        out
    }

    fn walk_bookmarks(
        &self,
        api: &PdfiumApi,
        parent: *mut c_void,
        depth: usize,
        out: &mut Vec<PdfBookmark>,
    ) {
        if depth > 4 || out.len() >= 300 {
            return;
        }
        unsafe {
            let mut bm = (api.bm_first_child)(self.doc_handle, parent);
            while !bm.is_null() && out.len() < 300 {
                let len_bytes = (api.bm_get_title)(bm, std::ptr::null_mut(), 0) as usize;
                let mut title = String::new();
                if len_bytes >= 2 {
                    let mut buf = vec![0u16; len_bytes / 2];
                    (api.bm_get_title)(bm, buf.as_mut_ptr() as *mut c_void, len_bytes as c_ulong);
                    if let Some(0) = buf.last() {
                        buf.pop();
                    }
                    title = String::from_utf16_lossy(&buf).trim().to_string();
                }

                let dest = (api.bm_get_dest)(self.doc_handle, bm);
                if !dest.is_null() && !title.is_empty() {
                    let page_idx = (api.dest_get_page_index)(self.doc_handle, dest);
                    if page_idx >= 0 {
                        out.push(PdfBookmark {
                            title,
                            page_index: page_idx as usize,
                            depth,
                        });
                    }
                }

                self.walk_bookmarks(api, bm, depth + 1, out);
                bm = (api.bm_next_sibling)(self.doc_handle, bm);
            }
        }
    }

    pub fn extract_text_in_rect(&self, page_idx: usize, x: f64, y: f64, w: f64, h: f64) -> String {
        let Ok(api) = pdfium() else {
            return String::new();
        };
        let (_pw, ph_screen) = self.page_size(page_idx);
        let ph_pts = ph_screen / PDF_TO_SCREEN_DPI;

        let left = x / PDF_TO_SCREEN_DPI;
        let right = (x + w) / PDF_TO_SCREEN_DPI;
        let top = (ph_pts - y / PDF_TO_SCREEN_DPI).clamp(0.0, ph_pts);
        let bottom = (ph_pts - (y + h) / PDF_TO_SCREEN_DPI).clamp(0.0, ph_pts);

        unsafe {
            let page = (api.load_page)(self.doc_handle, page_idx as c_int);
            if page.is_null() {
                return String::new();
            }
            let tp = (api.text_load_page)(page);
            let mut result = String::new();
            if !tp.is_null() {
                let needed = (api.text_get_bounded_text)(
                    tp,
                    left.min(right),
                    top.max(bottom),
                    left.max(right),
                    top.min(bottom),
                    std::ptr::null_mut(),
                    0,
                );
                if needed > 1 {
                    let mut buf = vec![0u16; needed as usize];
                    let got = (api.text_get_bounded_text)(
                        tp,
                        left.min(right),
                        top.max(bottom),
                        left.max(right),
                        top.min(bottom),
                        buf.as_mut_ptr(),
                        needed,
                    );
                    if got > 0 {
                        let slice = &buf[..(got as usize).min(buf.len())];
                        let trimmed_nul = slice.split(|&c| c == 0).next().unwrap_or(&[]);
                        result = String::from_utf16_lossy(trimmed_nul).trim().to_string();
                    }
                }
                (api.text_close_page)(tp);
            }
            (api.close_page)(page);
            result
        }
    }

    pub fn select_text_between(
        &self,
        page_idx: usize,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    ) -> (String, Vec<PdfSearchRect>) {
        let Ok(api) = pdfium() else {
            return (String::new(), Vec::new());
        };
        let (_pw, ph_screen) = self.page_size(page_idx);
        let ph_pts = ph_screen / PDF_TO_SCREEN_DPI;

        let px1 = x1 / PDF_TO_SCREEN_DPI;
        let py1 = ph_pts - y1 / PDF_TO_SCREEN_DPI;
        let px2 = x2 / PDF_TO_SCREEN_DPI;
        let py2 = ph_pts - y2 / PDF_TO_SCREEN_DPI;

        unsafe {
            let page = (api.load_page)(self.doc_handle, page_idx as c_int);
            if page.is_null() {
                return (String::new(), Vec::new());
            }
            let tp = (api.text_load_page)(page);
            let mut text = String::new();
            let mut rects = Vec::new();
            if !tp.is_null() {
                let c1 = (api.text_get_char_index_at_pos)(tp, px1, py1, 18.0, 18.0);
                let c2 = (api.text_get_char_index_at_pos)(tp, px2, py2, 18.0, 18.0);
                if c1 >= 0 && c2 >= 0 {
                    let start = c1.min(c2);
                    let end = c1.max(c2);
                    let count = (end - start + 1).max(1);
                    let mut buf = vec![0u16; (count + 2) as usize];
                    let written = (api.text_get_text)(tp, start, count, buf.as_mut_ptr());
                    if written > 1 {
                        let slice = &buf[..(written as usize).min(buf.len())];
                        let clean = slice.split(|&c| c == 0).next().unwrap_or(&[]);
                        text = String::from_utf16_lossy(clean).trim().to_string();
                    }
                    let n_rects = (api.text_count_rects)(tp, start, count);
                    for r in 0..n_rects {
                        let (mut l, mut t, mut ri, mut b) = (0.0, 0.0, 0.0, 0.0);
                        if (api.text_get_rect)(tp, r, &mut l, &mut t, &mut ri, &mut b) != 0 {
                            let top_y = (ph_pts - t).max(0.0) * PDF_TO_SCREEN_DPI;
                            let bot_y = (ph_pts - b).max(0.0) * PDF_TO_SCREEN_DPI;
                            let x0 = l.min(ri) * PDF_TO_SCREEN_DPI;
                            let w0 = (ri - l).abs() * PDF_TO_SCREEN_DPI;
                            rects.push(PdfSearchRect {
                                x: x0,
                                y: top_y,
                                w: w0.max(3.0),
                                h: (bot_y - top_y).abs().max(4.0),
                            });
                        }
                    }
                }
                (api.text_close_page)(tp);
            }
            (api.close_page)(page);

            if text.is_empty() {
                let rx = x1.min(x2);
                let ry = y1.min(y2);
                let rw = (x2 - x1).abs();
                let rh = (y2 - y1).abs();
                if rw > 6.0 && rh > 6.0 {
                    let fallback = self.extract_text_in_rect(page_idx, rx, ry, rw, rh);
                    if !fallback.is_empty() {
                        text = fallback;
                        rects.push(PdfSearchRect { x: rx, y: ry, w: rw, h: rh });
                    }
                }
            }
            (text, rects)
        }
    }

    pub fn detect_table_rows(&self, page_idx: usize, x: f64, y: f64, w: f64, h: f64) -> Vec<f64> {
        let Ok(api) = pdfium() else {
            return Vec::new();
        };
        let (_pw, ph_screen) = self.page_size(page_idx);
        let ph_pts = ph_screen / PDF_TO_SCREEN_DPI;
        let mut line_centers: Vec<f64> = Vec::new();

        unsafe {
            let page = (api.load_page)(self.doc_handle, page_idx as c_int);
            if page.is_null() {
                return Vec::new();
            }
            let tp = (api.text_load_page)(page);
            if !tp.is_null() {
                let total = (api.text_count_chars)(tp).max(0);
                for idx in 0..total {
                    let (mut l, mut r, mut b, mut t) = (0.0, 0.0, 0.0, 0.0);
                    if (api.text_get_char_box)(tp, idx, &mut l, &mut r, &mut b, &mut t) != 0 {
                        let cx = ((l + r) * 0.5) * PDF_TO_SCREEN_DPI;
                        let cy = (ph_pts - (t + b) * 0.5) * PDF_TO_SCREEN_DPI;
                        if cx >= x && cx <= x + w && cy >= y && cy <= y + h {
                            line_centers.push(cy);
                        }
                    }
                }
                (api.text_close_page)(tp);
            }
            (api.close_page)(page);
        }

        if line_centers.is_empty() {
            return Vec::new();
        }
        line_centers.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let mut line_bands: Vec<(f64, f64)> = Vec::new();
        for cy in line_centers {
            if let Some(last) = line_bands.last_mut() {
                if (cy - last.1).abs() <= 7.5 {
                    last.1 = last.1.max(cy);
                } else {
                    line_bands.push((cy, cy));
                }
            } else {
                line_bands.push((cy, cy));
            }
        }

        let mut dividers = Vec::new();
        for pair in line_bands.windows(2) {
            let mid = (pair[0].1 + pair[1].0) * 0.5;
            if mid > y + 6.0 && mid < y + h - 6.0 {
                dividers.push(mid);
            }
        }
        dividers
    }

    pub fn extract_table(
        &self,
        page_idx: usize,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        row_ys: &[f64],
        col_xs: &[f64],
        markdown: bool,
    ) -> String {
        let mut ys = vec![y];
        ys.extend(row_ys.iter().copied().filter(|&ry| ry > y + 2.0 && ry < y + h - 2.0));
        ys.push(y + h);
        ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let mut xs = vec![x];
        xs.extend(col_xs.iter().copied().filter(|&cx| cx > x + 2.0 && cx < x + w - 2.0));
        xs.push(x + w);
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let mut rows_out: Vec<Vec<String>> = Vec::new();
        for r_win in ys.windows(2) {
            let mut row_cells = Vec::new();
            for c_win in xs.windows(2) {
                let raw = self.extract_text_in_rect(
                    page_idx,
                    c_win[0],
                    r_win[0],
                    c_win[1] - c_win[0],
                    r_win[1] - r_win[0],
                );
                let clean = raw
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                row_cells.push(clean);
            }
            rows_out.push(row_cells);
        }

        if markdown {
            let mut out = String::new();
            for (i, row) in rows_out.iter().enumerate() {
                out.push_str("| ");
                out.push_str(&row.join(" | "));
                out.push_str(" |\n");
                if i == 0 {
                    out.push('|');
                    for _ in row {
                        out.push_str(" --- |");
                    }
                    out.push('\n');
                }
            }
            out.trim_end().to_string()
        } else {
            rows_out
                .iter()
                .map(|r| r.join("\t"))
                .collect::<Vec<_>>()
                .join("\n")
        }
    }

    pub fn link_at_point(&self, page_idx: usize, x: f64, y: f64) -> Option<PdfLinkTarget> {
        let api = pdfium().ok()?;
        let (_pw, ph_screen) = self.page_size(page_idx);
        let ph_pts = ph_screen / PDF_TO_SCREEN_DPI;
        let px = x / PDF_TO_SCREEN_DPI;
        let py = ph_pts - y / PDF_TO_SCREEN_DPI;

        unsafe {
            let page = (api.load_page)(self.doc_handle, page_idx as c_int);
            if page.is_null() {
                return None;
            }
            let link = (api.link_get_at_point)(page, px, py);
            let mut target = None;
            if !link.is_null() {
                let dest = (api.link_get_dest)(self.doc_handle, link);
                if !dest.is_null() {
                    let p = (api.dest_get_page_index)(self.doc_handle, dest);
                    if p >= 0 {
                        target = Some(PdfLinkTarget::Page(p as usize));
                    }
                } else {
                    let act = (api.link_get_action)(link);
                    if !act.is_null() {
                        match (api.action_get_type)(act) {
                            1 => {
                                let d = (api.action_get_dest)(self.doc_handle, act);
                                if !d.is_null() {
                                    let p = (api.dest_get_page_index)(self.doc_handle, d);
                                    if p >= 0 {
                                        target = Some(PdfLinkTarget::Page(p as usize));
                                    }
                                }
                            }
                            3 => {
                                let len = (api.action_get_uri_path)(
                                    self.doc_handle,
                                    act,
                                    std::ptr::null_mut(),
                                    0,
                                ) as usize;
                                if len > 1 {
                                    let mut buf = vec![0u8; len];
                                    (api.action_get_uri_path)(
                                        self.doc_handle,
                                        act,
                                        buf.as_mut_ptr() as *mut c_char,
                                        len as c_ulong,
                                    );
                                    let clean = buf.split(|&b| b == 0).next().unwrap_or(&[]);
                                    let uri = String::from_utf8_lossy(clean).trim().to_string();
                                    if !uri.is_empty() {
                                        target = Some(PdfLinkTarget::Uri(uri));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            (api.close_page)(page);
            target
        }
    }

    pub fn save_with_annotations(&self, annots: &[Annotation], out_path: &Path) -> Result<(), String> {
        let api = pdfium()?;
        let doc = unsafe {
            (api.load_mem_doc)(
                self._bytes.as_ptr() as *const c_void,
                self._bytes.len() as c_int,
                std::ptr::null(),
            )
        };
        if doc.is_null() {
            return Err("Could not reopen PDF document for saving".into());
        }

        for page_idx in 0..self.page_count() {
            let page_annots: Vec<&Annotation> =
                annots.iter().filter(|a| a.page_index == page_idx).collect();
            if page_annots.is_empty() {
                continue;
            }
            let (_pw, ph_screen) = self.page_size(page_idx);
            let ph_pts = ph_screen / PDF_TO_SCREEN_DPI;

            unsafe {
                let page = (api.load_page)(doc, page_idx as c_int);
                if page.is_null() {
                    continue;
                }
                for a in page_annots {
                    let subtype: c_int = match a.kind {
                        AnnotTool::PopupNote => 1,   // FPDF_ANNOT_TEXT
                        AnnotTool::InlineNote | AnnotTool::Typewriter => 3, // FPDF_ANNOT_FREETEXT
                        AnnotTool::Line => 4,        // FPDF_ANNOT_LINE
                        AnnotTool::Ellipse => 6,     // FPDF_ANNOT_CIRCLE
                        AnnotTool::Polygon => 7,     // FPDF_ANNOT_POLYGON
                        AnnotTool::Highlight => 9,   // FPDF_ANNOT_HIGHLIGHT
                        AnnotTool::Underline => 10,  // FPDF_ANNOT_UNDERLINE
                        AnnotTool::Stamp => 13,      // FPDF_ANNOT_STAMP
                        AnnotTool::Freehand => 15,   // FPDF_ANNOT_INK
                    };
                    let handle = (api.page_create_annot)(page, subtype);
                    if handle.is_null() {
                        continue;
                    }

                    let to_pdf_x = |sx: f64| -> c_float { (sx / PDF_TO_SCREEN_DPI) as c_float };
                    let to_pdf_y =
                        |sy: f64| -> c_float { (ph_pts - sy / PDF_TO_SCREEN_DPI) as c_float };

                    let rect = match &a.geometry {
                        AnnotGeometry::Quads(qs) => {
                            let mut min_x = f64::MAX;
                            let mut min_y = f64::MAX;
                            let mut max_x = f64::MIN;
                            let mut max_y = f64::MIN;
                            for q in qs {
                                min_x = min_x.min(q.x);
                                min_y = min_y.min(q.y);
                                max_x = max_x.max(q.x + q.w);
                                max_y = max_y.max(q.y + q.h);
                                let qp = FsQuadPointsF {
                                    x1: to_pdf_x(q.x),
                                    y1: to_pdf_y(q.y),
                                    x2: to_pdf_x(q.x + q.w),
                                    y2: to_pdf_y(q.y),
                                    x3: to_pdf_x(q.x),
                                    y3: to_pdf_y(q.y + q.h),
                                    x4: to_pdf_x(q.x + q.w),
                                    y4: to_pdf_y(q.y + q.h),
                                };
                                (api.annot_append_attachment_points)(handle, &qp);
                            }
                            if min_x <= max_x {
                                FsRectF {
                                    left: to_pdf_x(min_x),
                                    top: to_pdf_y(min_y),
                                    right: to_pdf_x(max_x),
                                    bottom: to_pdf_y(max_y),
                                }
                            } else {
                                FsRectF { left: 0.0, top: 20.0, right: 20.0, bottom: 0.0 }
                            }
                        }
                        AnnotGeometry::Point { x, y } => {
                            let (bw, bh) = match a.kind {
                                AnnotTool::PopupNote => (24.0, 24.0),
                                AnnotTool::Stamp => (120.0, 32.0),
                                _ => (220.0, 36.0),
                            };
                            FsRectF {
                                left: to_pdf_x(*x),
                                top: to_pdf_y(*y),
                                right: to_pdf_x(*x + bw),
                                bottom: to_pdf_y(*y + bh),
                            }
                        }
                        AnnotGeometry::Rect(r) => FsRectF {
                            left: to_pdf_x(r.x),
                            top: to_pdf_y(r.y),
                            right: to_pdf_x(r.x + r.w),
                            bottom: to_pdf_y(r.y + r.h),
                        },
                        AnnotGeometry::Line { x1, y1, x2, y2 } => FsRectF {
                            left: to_pdf_x(x1.min(*x2) - 4.0),
                            top: to_pdf_y(y1.min(*y2) - 4.0),
                            right: to_pdf_x(x1.max(*x2) + 4.0),
                            bottom: to_pdf_y(y1.max(*y2) + 4.0),
                        },
                        AnnotGeometry::Points(pts) => {
                            let pdf_pts: Vec<FsPointF> = pts
                                .iter()
                                .map(|&(px, py)| FsPointF { x: to_pdf_x(px), y: to_pdf_y(py) })
                                .collect();
                            if !pdf_pts.is_empty() && a.kind == AnnotTool::Freehand {
                                (api.annot_add_ink_stroke)(handle, pdf_pts.as_ptr(), pdf_pts.len());
                            }
                            let mut min_x = f64::MAX;
                            let mut min_y = f64::MAX;
                            let mut max_x = f64::MIN;
                            let mut max_y = f64::MIN;
                            for &(px, py) in pts {
                                min_x = min_x.min(px);
                                min_y = min_y.min(py);
                                max_x = max_x.max(px);
                                max_y = max_y.max(py);
                            }
                            if min_x <= max_x {
                                FsRectF {
                                    left: to_pdf_x(min_x - 4.0),
                                    top: to_pdf_y(min_y - 4.0),
                                    right: to_pdf_x(max_x + 4.0),
                                    bottom: to_pdf_y(max_y + 4.0),
                                }
                            } else {
                                FsRectF { left: 0.0, top: 20.0, right: 20.0, bottom: 0.0 }
                            }
                        }
                    };

                    (api.annot_set_rect)(handle, &rect);
                    (api.annot_set_color)(
                        handle,
                        0,
                        a.color.r as c_uint,
                        a.color.g as c_uint,
                        a.color.b as c_uint,
                        a.color.a as c_uint,
                    );
                    (api.annot_set_border)(handle, 0.0, 0.0, a.stroke_width as c_float);
                    (api.annot_set_flags)(handle, 4); // FPDF_ANNOT_FLAG_PRINT
                    if !a.text.is_empty() {
                        let mut utf16: Vec<u16> = a.text.encode_utf16().collect();
                        utf16.push(0);
                        (api.annot_set_string_value)(
                            handle,
                            b"Contents\0".as_ptr() as *const c_char,
                            utf16.as_ptr(),
                        );
                    }
                    (api.page_close_annot)(handle);
                }
                (api.close_page)(page);
            }
        }

        let mut out_bytes: Vec<u8> = Vec::new();
        let mut writer = FpdfFileWrite {
            version: 1,
            write_block: pdfium_write_block,
            buf: &mut out_bytes as *mut Vec<u8>,
        };
        let ok = unsafe { (api.save_as_copy)(doc, &mut writer as *mut FpdfFileWrite, 0) };
        unsafe {
            (api.close_doc)(doc);
        }
        if ok == 0 || out_bytes.is_empty() {
            return Err("PDFium FPDF_SaveAsCopy failed".into());
        }

        fs::write(out_path, &out_bytes).map_err(|e| format!("Failed to write saved PDF: {e}"))
    }
}

/// Applies Night Paper or Warm Sepia reading filter in-place on BGRA pixel buffer.
fn apply_paper_filter(bgra: &mut [u8], mode: PaperMode) {
    match mode {
        PaperMode::Original => {}
        PaperMode::Night => {
            // Soft inverted dark-paper reading matrix (comfortable contrast on eyes)
            for px in bgra.chunks_exact_mut(4) {
                let b = px[0] as f32;
                let g = px[1] as f32;
                let r = px[2] as f32;
                px[2] = (238.0 - 0.88 * r).clamp(0.0, 255.0) as u8;
                px[1] = (240.0 - 0.88 * g).clamp(0.0, 255.0) as u8;
                px[0] = (246.0 - 0.86 * b).clamp(0.0, 255.0) as u8;
            }
        }
        PaperMode::Sepia => {
            // Warm vintage paper reading tint
            for px in bgra.chunks_exact_mut(4) {
                let b = px[0] as f32;
                let g = px[1] as f32;
                let r = px[2] as f32;
                let nr = (0.95 * r + 0.04 * g + 0.01 * b + 6.0).clamp(0.0, 255.0);
                let ng = (0.02 * r + 0.90 * g + 0.02 * b + 2.0).clamp(0.0, 255.0);
                let nb = (0.02 * g + 0.78 * b - 4.0).clamp(0.0, 255.0);
                px[2] = nr as u8;
                px[1] = ng as u8;
                px[0] = nb as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::{AnnotColor, Rect2D};

    fn build_minimal_pdf() -> Vec<u8> {
        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n");
        let o1 = pdf.len();
        pdf.extend_from_slice(b"1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n");
        let o2 = pdf.len();
        pdf.extend_from_slice(b"2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n");
        let o3 = pdf.len();
        pdf.extend_from_slice(
            b"3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >> endobj\n",
        );
        let xref = pdf.len();
        pdf.extend_from_slice(
            format!(
                "xref\n0 4\n0000000000 65535 f \n{o1:010} 00000 n \n{o2:010} 00000 n \n{o3:010} 00000 n \n"
            )
            .as_bytes(),
        );
        pdf.extend_from_slice(
            format!("trailer << /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        pdf
    }

    #[test]
    fn test_pdfium_save_annotations_roundtrip() {
        // Run from workspace where lib/libpdfium.so exists (skip gracefully if shared lib missing)
        if !Path::new("lib/libpdfium.so").exists() {
            return;
        }
        let doc = PdfDocument::open_bytes(build_minimal_pdf()).expect("open minimal PDF");
        assert_eq!(doc.page_count(), 1);
        assert_eq!(doc.page_annot_count(0), 0);

        let annots = vec![
            Annotation {
                id: 1,
                page_index: 0,
                kind: AnnotTool::Highlight,
                color: AnnotColor::YELLOW,
                stroke_width: 2.0,
                text: String::new(),
                geometry: AnnotGeometry::Quads(vec![Rect2D { x: 40.0, y: 80.0, w: 120.0, h: 16.0 }]),
            },
            Annotation {
                id: 2,
                page_index: 0,
                kind: AnnotTool::Freehand,
                color: AnnotColor::RED,
                stroke_width: 3.0,
                text: String::new(),
                geometry: AnnotGeometry::Points(vec![(50.0, 200.0), (110.0, 240.0), (160.0, 220.0)]),
            },
            Annotation {
                id: 3,
                page_index: 0,
                kind: AnnotTool::PopupNote,
                color: AnnotColor::ORANGE,
                stroke_width: 2.0,
                text: "בדיקה בעברית".into(),
                geometry: AnnotGeometry::Point { x: 180.0, y: 120.0 },
            },
        ];

        let out_path = std::env::temp_dir().join("studio_reader_annot_test.pdf");
        doc.save_with_annotations(&annots, &out_path).unwrap();

        let reloaded = PdfDocument::open(&out_path).unwrap();
        let _ = fs::remove_file(&out_path);
        assert_eq!(reloaded.page_annot_count(0), 3);
    }
}
