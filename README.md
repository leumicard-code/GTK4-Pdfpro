# Studio Reader V3
<img width="1410" height="1118" alt="image" src="https://github.com/user-attachments/assets/eafe32f3-130a-4b3b-a717-f8bd7ab35c12" />

A lightweight, fast, and clean document reader — PDF, Okular, Markdown & Text.

Built with **Pure Rust + GTK 4 + PDFium**. No bloat. No delay. No tracking.

**3.1 MB Flatpak. 270 KB of source code. 0 warnings.**

Studio Reader is a real replacement for the old, heavy Okular — with tabs, tools, and annotations, but without the weight.

---

## Why Studio Reader?

Most document readers today are heavy, slow, and bloated:

- Okular — 60+ MB, C++ + Qt, code from 2002, no tabs, slow.
- Adobe Reader — 300+ MB, needs an account, needs the cloud, needs updates every day.
- Firefox PDF Viewer — 330 MB, needs USER.JS to move at all.

Studio Reader is different:

- **3.1 MB total.** Less than one photo on your phone.
- **Opens instantly.** No 5-second thinking. Like a fighter jet.
- **Pure Rust + GTK 4 + PDFium.** No layers. No legacy code from 2002.
- **No tracking. No cloud. No account.** Just read your files.

This is software engineering: build it right, without layers, so it is fast, easy to maintain, and fun to improve.

---

## Features

### Tabs
- Open many documents in tabs — Files, Outline, Welcome.
- Okular has no tabs. Studio Reader does.
- Switch between PDFs without closing anything.

### Tools

| Tool | Shortcut | What it does |
| :--- | :--- | :--- |
| Browse | Ctrl+1 | Normal mouse. Left button drags the document and follows links. Right button adds bookmarks and Fit to Width. |
| Zoom Box | Ctrl+2 | Left button + drag zooms to the selected area. Right button goes back to previous zoom. |
| Area Selection | Ctrl+3 | Draw a rectangle. Copy to clipboard, speak the text, or save the region as an image. |
| Text Selection | Ctrl+4 | Select text with left button + drag. Right button copies to clipboard or speaks the selection. |
| Table Selection | Ctrl+5 | Draw a rectangle around a table, divide into rows and columns. Left click removes a line and merges. Right click copies the table. |
| Magnifier | Ctrl+6 | Press and hold left button to activate magnifier. Each pixel becomes 10 pixels in the magnifier widget. |
| Annotations | F6 | Open the annotation toolbar. |

### Annotations

Two kinds, like Okular — but lighter:

**Text annotations** — for files with text (e.g. PDF):
- Yellow Highlighter
- Black Underlining

**Graphic annotations** — for any format:
- Pop-up Note, Inline Note, Freehand Line, Highlighter, Straight Line, Polygon, Stamp, Underline, Ellipse, Typewriter

Save annotations directly into the PDF with File → Save / File → Save As.
Okular archive (`.okular`) roundtrip is also supported, written in pure Rust with no external ZIP dependencies.

### Sidebar
- File list on the left.
- Draggable with the mouse — make it bigger to see more files, smaller to get more page space. You control it.

### Themes
- 24 themes — Nord, Tokyo Night Dark, Sepia, and more.
- Elegant, no loud glaring colors. Clean and professional.

### Performance
- Renders only the pages you see.
- Smooth drag — like butter, no jumps.
- Sharp zoom — 271%, 1600%, still sharp, no blur.

---

## Architecture

No layers. No bloat. One tight Rust binary.

```
Studio Reader V3
├── Pure Rust (270 KB source)
├── GTK 4 — sits directly on the GPU
└── PDFium (Google) — loaded dynamically
```

- **PDFium** — The PDF engine from Google, used by Chrome. Fast, stable, tested by billions of users every day. BSD license.
- **GTK 4** — Modern, clean, professional UI. No Adwaita bloat.
- **Rust** — Memory safety at compile time. The borrow checker catches two mutable references to `AppState` before the program even runs. In C++ that would be a dangling pointer or silent corruption exploding after 30 minutes.

Instead of dragging QtCore + QtWidgets + KF6 + KParts + Poppler-Qt, Studio Reader is one binary. No mediators. No legacy code from 2002.

### Safety — Real Example

Page drag bug (RefCell re-entrancy):

- `drag.connect_drag_update` held `st.borrow_mut()` and called `hadj.set_value()`.
- GTK fired `value-changed`, which tried `st_scroll.borrow_mut()` on the same RefCell → panic → SIGABRT.
- Fix: Calculate scroll values outside the lock, release `borrow_mut()` first, then call `set_value()`. Use `try_borrow_mut()` in `value-changed` handlers so a locked state never crashes.
- Result: Drag is smooth, relative to current scroll (`hadj.value() - dx`, `vadj.value() - dy`), no jumps.

In Rust, the bug stops immediately, in a controlled and safe way, with no memory leak or heap garbage. Fixed in one minute, cleanly.

---

## Build

### Requirements
- Rust (stable)
- GTK 4
- PDFium

### Build Release

```bash
cargo build --release
```

Binary is at:
```
target/release/studio-reader
```

### Run Tests

```bash
cargo test --release
```

Current status: **4/4 tests pass**
- `test_crc32_known_vector`
- `test_hit_test_annotation`
- `test_okular_archive_roundtrip`
- `test_pdfium_save_annotations_roundtrip`

Build: **0 warnings**.

### Flatpak

```bash
# Build Flatpak (example)
# Output: StudioReader-3.0.0-x86_64.flatpak (3.1 MB)
```

Older versions (1.1.0, 2.0.0) are kept alongside the new one. Nothing is deleted.

---

## Usage

1. Open Studio Reader.
2. Open a PDF, Okular archive, Markdown, or Text file.
3. Use tabs to switch between documents.
4. Press `Ctrl+1` for Browse, drag the page with the mouse.
5. Press `Ctrl+2` for Zoom Box, drag to zoom to an area.
6. Press `F6` for Annotations, highlight and add notes.
7. Save with File → Save — annotations are saved inside the PDF.

---

## Philosophy

- **Lightweight first.** If it is heavy, it is wrong.
- **No spoon-feeding.** Understand every line. The agent is a teacher, not a worker.
- **No toaster.** The user must know what happens in the engine. No hidden background magic.
- **Code is knowledge.** Never throw code away. 270 KB is easy to understand, easy to revert, easy to maintain.
- **Software never ends.** There is always something to improve. That is our profession.

---

## License

See LICENSE file.

---

## Credits

Built by Shay Kadosh with Gemini Neon agent.
Engine: PDFium (Google, BSD).
UI: GTK 4.
Language: Pure Rust.

Studio Reader V3 — Fast. Light. Clean. Yours.
