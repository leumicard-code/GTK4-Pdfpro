// ============================================================================
// icons.rs — Anti-Aliased Cairo Studio Vector Icons (24x24 normalized grid)
// ============================================================================

use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;

use gtk::cairo::{Context, LineCap, LineJoin};
use gtk::prelude::*;
use gtk::DrawingArea;

use crate::themes::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Open,
    Prev,
    Next,
    Search,
    ZoomOut,
    ZoomIn,
    Scroll,
    Sidebar,
    Paper,
    Theme,
    Book,
    PdfBadge,
    MdBadge,
    TxtBadge,
    Browse,
    ZoomBox,
    AreaSelect,
    TextSelect,
    TableSelect,
    Magnifier,
    Annotate,
    Save,
}

pub fn draw_icon_24(cr: &Context, kind: IconKind, fg: Rgb) {
    let (r, g, b) = fg.cairo();
    cr.set_source_rgb(r, g, b);
    cr.set_line_cap(LineCap::Round);
    cr.set_line_join(LineJoin::Round);
    cr.set_line_width(1.9);

    match kind {
        IconKind::Open => {
            cr.move_to(3.0, 7.2);
            cr.line_to(4.6, 5.2);
            cr.line_to(9.5, 5.2);
            cr.line_to(11.6, 7.5);
            cr.line_to(19.8, 7.5);
            cr.line_to(21.0, 8.8);
            cr.line_to(21.0, 18.0);
            cr.line_to(19.6, 19.2);
            cr.line_to(4.4, 19.2);
            cr.line_to(3.0, 18.0);
            cr.close_path();
            let _ = cr.stroke();
        }
        IconKind::Prev => {
            cr.set_line_width(2.2);
            cr.move_to(15.0, 5.5);
            cr.line_to(8.5, 12.0);
            cr.line_to(15.0, 18.5);
            let _ = cr.stroke();
        }
        IconKind::Next => {
            cr.set_line_width(2.2);
            cr.move_to(9.0, 5.5);
            cr.line_to(15.5, 12.0);
            cr.line_to(9.0, 18.5);
            let _ = cr.stroke();
        }
        IconKind::Search => {
            cr.arc(10.6, 10.6, 6.2, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            cr.move_to(15.3, 15.3);
            cr.line_to(20.4, 20.4);
            let _ = cr.stroke();
        }
        IconKind::ZoomOut => {
            cr.arc(10.6, 10.6, 6.2, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            cr.move_to(7.8, 10.6);
            cr.line_to(13.4, 10.6);
            cr.move_to(15.3, 15.3);
            cr.line_to(20.4, 20.4);
            let _ = cr.stroke();
        }
        IconKind::ZoomIn => {
            cr.arc(10.6, 10.6, 6.2, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            cr.move_to(7.8, 10.6);
            cr.line_to(13.4, 10.6);
            cr.move_to(10.6, 7.8);
            cr.line_to(10.6, 13.4);
            cr.move_to(15.3, 15.3);
            cr.line_to(20.4, 20.4);
            let _ = cr.stroke();
        }
        IconKind::Scroll => {
            cr.rectangle(5.0, 3.8, 14.0, 7.2);
            cr.rectangle(5.0, 13.0, 14.0, 7.2);
            let _ = cr.stroke();
        }
        IconKind::Sidebar => {
            cr.rectangle(3.5, 4.5, 17.0, 15.0);
            cr.move_to(9.5, 4.5);
            cr.line_to(9.5, 19.5);
            let _ = cr.stroke();
        }
        IconKind::Paper => {
            cr.arc(12.0, 12.0, 4.0, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            for i in 0..8 {
                let a = i as f64 * PI / 4.0;
                cr.move_to(12.0 + a.cos() * 6.5, 12.0 + a.sin() * 6.5);
                cr.line_to(12.0 + a.cos() * 9.0, 12.0 + a.sin() * 9.0);
            }
            let _ = cr.stroke();
        }
        IconKind::Theme => {
            cr.arc(12.0, 12.0, 8.5, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            for (x, y) in [(8.8, 9.5), (12.8, 8.2), (15.8, 11.0), (14.5, 15.2)] {
                cr.arc(x, y, 1.35, 0.0, 2.0 * PI);
                let _ = cr.fill();
            }
        }
        IconKind::Book => {
            cr.move_to(3.0, 6.0);
            cr.curve_to(6.0, 5.0, 9.5, 5.5, 12.0, 7.5);
            cr.curve_to(14.5, 5.5, 18.0, 5.0, 21.0, 6.0);
            cr.line_to(21.0, 18.5);
            cr.curve_to(18.0, 17.5, 14.5, 18.0, 12.0, 19.8);
            cr.curve_to(9.5, 18.0, 6.0, 17.5, 3.0, 18.5);
            cr.close_path();
            cr.move_to(12.0, 7.5);
            cr.line_to(12.0, 19.8);
            let _ = cr.stroke();
        }
        IconKind::PdfBadge => {
            cr.set_source_rgb(0.86, 0.25, 0.28);
            cr.rectangle(4.5, 3.0, 15.0, 18.0);
            let _ = cr.stroke();
            cr.move_to(8.0, 9.5);
            cr.line_to(16.0, 9.5);
            cr.move_to(8.0, 13.5);
            cr.line_to(16.0, 13.5);
            cr.move_to(8.0, 17.0);
            cr.line_to(13.0, 17.0);
            let _ = cr.stroke();
        }
        IconKind::MdBadge => {
            cr.rectangle(4.0, 4.5, 16.0, 15.0);
            let _ = cr.stroke();
            cr.move_to(7.5, 15.0);
            cr.line_to(7.5, 9.0);
            cr.line_to(10.0, 12.0);
            cr.line_to(12.5, 9.0);
            cr.line_to(12.5, 15.0);
            cr.move_to(16.2, 9.0);
            cr.line_to(16.2, 15.0);
            let _ = cr.stroke();
        }
        IconKind::TxtBadge => {
            cr.rectangle(4.5, 3.0, 15.0, 18.0);
            let _ = cr.stroke();
            cr.move_to(8.0, 8.5);
            cr.line_to(16.0, 8.5);
            cr.move_to(8.0, 12.5);
            cr.line_to(16.0, 12.5);
            cr.move_to(8.0, 16.5);
            cr.line_to(13.5, 16.5);
            let _ = cr.stroke();
        }
        IconKind::Browse => {
            // Crisp pointer arrow / hand browse cursor
            cr.move_to(6.0, 4.0);
            cr.line_to(6.0, 18.0);
            cr.line_to(10.0, 14.5);
            cr.line_to(13.2, 20.5);
            cr.line_to(15.6, 19.3);
            cr.line_to(12.4, 13.3);
            cr.line_to(17.5, 13.0);
            cr.close_path();
            let _ = cr.stroke();
        }
        IconKind::ZoomBox => {
            // Magnifying glass with dashed box inside
            cr.arc(10.5, 10.5, 6.5, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            cr.set_dash(&[2.0, 1.8], 0.0);
            cr.rectangle(7.8, 7.8, 5.4, 5.4);
            let _ = cr.stroke();
            cr.set_dash(&[], 0.0);
            cr.move_to(15.3, 15.3);
            cr.line_to(20.4, 20.4);
            let _ = cr.stroke();
        }
        IconKind::AreaSelect => {
            // Dashed selection marquee
            cr.set_dash(&[3.0, 2.5], 0.0);
            cr.rectangle(4.5, 5.5, 15.0, 13.0);
            let _ = cr.stroke();
            cr.set_dash(&[], 0.0);
            cr.move_to(17.0, 18.5);
            cr.line_to(21.0, 18.5);
            cr.move_to(19.0, 16.5);
            cr.line_to(19.0, 20.5);
            let _ = cr.stroke();
        }
        IconKind::TextSelect => {
            // I-beam text cursor
            cr.move_to(8.0, 4.5);
            cr.line_to(16.0, 4.5);
            cr.move_to(12.0, 4.5);
            cr.line_to(12.0, 19.5);
            cr.move_to(8.0, 19.5);
            cr.line_to(16.0, 19.5);
            cr.move_to(9.5, 12.0);
            cr.line_to(14.5, 12.0);
            let _ = cr.stroke();
        }
        IconKind::TableSelect => {
            // 3x3 table grid
            cr.rectangle(4.0, 5.0, 16.0, 14.0);
            cr.move_to(4.0, 9.6);
            cr.line_to(20.0, 9.6);
            cr.move_to(4.0, 14.3);
            cr.line_to(20.0, 14.3);
            cr.move_to(9.3, 5.0);
            cr.line_to(9.3, 19.0);
            cr.move_to(14.7, 5.0);
            cr.line_to(14.7, 19.0);
            let _ = cr.stroke();
        }
        IconKind::Magnifier => {
            // Loupe lens with 10x crosshair
            cr.arc(11.0, 11.0, 7.0, 0.0, 2.0 * PI);
            let _ = cr.stroke();
            cr.move_to(11.0, 7.5);
            cr.line_to(11.0, 14.5);
            cr.move_to(7.5, 11.0);
            cr.line_to(14.5, 11.0);
            cr.move_to(16.2, 16.2);
            cr.line_to(20.5, 20.5);
            let _ = cr.stroke();
        }
        IconKind::Annotate => {
            // Highlighter / pen nib
            cr.move_to(15.5, 4.0);
            cr.line_to(20.0, 8.5);
            cr.line_to(9.5, 19.0);
            cr.line_to(4.5, 19.5);
            cr.line_to(5.0, 14.5);
            cr.close_path();
            cr.move_to(13.0, 6.5);
            cr.line_to(17.5, 11.0);
            let _ = cr.stroke();
        }
        IconKind::Save => {
            // Floppy / save icon
            cr.move_to(4.5, 4.0);
            cr.line_to(16.5, 4.0);
            cr.line_to(19.5, 7.0);
            cr.line_to(19.5, 19.5);
            cr.line_to(4.5, 19.5);
            cr.close_path();
            cr.rectangle(7.5, 4.0, 7.0, 5.0);
            cr.rectangle(7.0, 13.0, 10.0, 6.5);
            let _ = cr.stroke();
        }
    }
}

/// Reusable themed Cairo vector icon widget.
#[derive(Clone)]
pub struct CairoIcon {
    pub area: DrawingArea,
    color: Rc<RefCell<Rgb>>,
}

impl CairoIcon {
    pub fn new(kind: IconKind, size: i32, color: Rgb) -> Self {
        let area = DrawingArea::builder()
            .content_width(size)
            .content_height(size)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        let col = Rc::new(RefCell::new(color));
        let col_c = Rc::clone(&col);
        area.set_draw_func(move |_, cr, w, h| {
            let s = (w.min(h) as f64) / 24.0;
            cr.save().ok();
            cr.scale(s, s);
            draw_icon_24(cr, kind, *col_c.borrow());
            cr.restore().ok();
        });
        Self { area, color: col }
    }

    pub fn set_color(&self, color: Rgb) {
        *self.color.borrow_mut() = color;
        self.area.queue_draw();
    }
}
