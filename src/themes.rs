// ============================================================================
// themes.rs — All 24 Studio Themes (ported 1:1 from Studio Code Editor)
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    pub fn rgba(self, a: f64) -> String {
        format!("rgba({}, {}, {}, {:.3})", self.0, self.1, self.2, a)
    }

    pub fn cairo(self) -> (f64, f64, f64) {
        (
            self.0 as f64 / 255.0,
            self.1 as f64 / 255.0,
            self.2 as f64 / 255.0,
        )
    }

    pub fn blend(self, other: Rgb, t: f64) -> Rgb {
        let lerp = |a: u8, b: u8| -> u8 {
            ((a as f64) + ((b as f64) - (a as f64)) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Rgb(lerp(self.0, other.0), lerp(self.1, other.1), lerp(self.2, other.2))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StudioTheme {
    pub name: &'static str,
    pub bg: Rgb,
    pub gutter: Rgb,
    pub text: Rgb,
    pub tab_bar: Rgb,
    pub status: Rgb,
    pub accent: Rgb,
    pub is_dark: bool,
}

pub const DEFAULT_THEME_IDX: usize = 19; // Rose Pine Dawn

pub const ALL_THEMES: &[StudioTheme] = &[
    StudioTheme {
        name: "Tokyo Night",
        bg: Rgb(26, 27, 38),
        gutter: Rgb(22, 22, 30),
        text: Rgb(192, 202, 245),
        tab_bar: Rgb(19, 20, 28),
        status: Rgb(22, 22, 30),
        accent: Rgb(122, 162, 247),
        is_dark: true,
    },
    StudioTheme {
        name: "Dracula",
        bg: Rgb(40, 42, 54),
        gutter: Rgb(33, 34, 44),
        text: Rgb(248, 248, 242),
        tab_bar: Rgb(25, 26, 34),
        status: Rgb(33, 34, 44),
        accent: Rgb(189, 147, 249),
        is_dark: true,
    },
    StudioTheme {
        name: "Catppuccin Mocha",
        bg: Rgb(30, 30, 46),
        gutter: Rgb(24, 24, 37),
        text: Rgb(205, 214, 244),
        tab_bar: Rgb(17, 17, 27),
        status: Rgb(24, 24, 37),
        accent: Rgb(203, 166, 247),
        is_dark: true,
    },
    StudioTheme {
        name: "Catppuccin Macchiato",
        bg: Rgb(36, 39, 58),
        gutter: Rgb(30, 32, 48),
        text: Rgb(202, 211, 245),
        tab_bar: Rgb(24, 25, 38),
        status: Rgb(30, 32, 48),
        accent: Rgb(198, 160, 246),
        is_dark: true,
    },
    StudioTheme {
        name: "Catppuccin Frappe",
        bg: Rgb(48, 52, 70),
        gutter: Rgb(41, 44, 60),
        text: Rgb(198, 208, 245),
        tab_bar: Rgb(35, 38, 52),
        status: Rgb(41, 44, 60),
        accent: Rgb(202, 158, 230),
        is_dark: true,
    },
    StudioTheme {
        name: "Catppuccin Latte",
        bg: Rgb(239, 241, 245),
        gutter: Rgb(230, 233, 239),
        text: Rgb(76, 79, 105),
        tab_bar: Rgb(220, 224, 232),
        status: Rgb(230, 233, 239),
        accent: Rgb(136, 57, 239),
        is_dark: false,
    },
    StudioTheme {
        name: "Nord",
        bg: Rgb(46, 52, 64),
        gutter: Rgb(39, 44, 54),
        text: Rgb(216, 222, 233),
        tab_bar: Rgb(34, 39, 48),
        status: Rgb(39, 44, 54),
        accent: Rgb(136, 192, 208),
        is_dark: true,
    },
    StudioTheme {
        name: "Gruvbox Dark",
        bg: Rgb(40, 40, 40),
        gutter: Rgb(29, 32, 33),
        text: Rgb(235, 219, 178),
        tab_bar: Rgb(24, 26, 27),
        status: Rgb(29, 32, 33),
        accent: Rgb(254, 128, 25),
        is_dark: true,
    },
    StudioTheme {
        name: "Gruvbox Light",
        bg: Rgb(251, 241, 199),
        gutter: Rgb(242, 229, 188),
        text: Rgb(60, 56, 54),
        tab_bar: Rgb(235, 219, 178),
        status: Rgb(242, 229, 188),
        accent: Rgb(175, 58, 3),
        is_dark: false,
    },
    StudioTheme {
        name: "Solarized Dark",
        bg: Rgb(0, 43, 54),
        gutter: Rgb(7, 54, 66),
        text: Rgb(147, 161, 161),
        tab_bar: Rgb(0, 33, 42),
        status: Rgb(7, 54, 66),
        accent: Rgb(38, 139, 210),
        is_dark: true,
    },
    StudioTheme {
        name: "Solarized Light",
        bg: Rgb(253, 246, 227),
        gutter: Rgb(238, 232, 213),
        text: Rgb(88, 110, 117),
        tab_bar: Rgb(230, 223, 202),
        status: Rgb(238, 232, 213),
        accent: Rgb(38, 139, 210),
        is_dark: false,
    },
    StudioTheme {
        name: "GitHub Dark",
        bg: Rgb(13, 17, 23),
        gutter: Rgb(9, 13, 19),
        text: Rgb(201, 209, 217),
        tab_bar: Rgb(6, 9, 15),
        status: Rgb(9, 13, 19),
        accent: Rgb(88, 166, 255),
        is_dark: true,
    },
    StudioTheme {
        name: "GitHub Light",
        bg: Rgb(255, 255, 255),
        gutter: Rgb(246, 248, 250),
        text: Rgb(31, 35, 40),
        tab_bar: Rgb(238, 241, 244),
        status: Rgb(246, 248, 250),
        accent: Rgb(9, 105, 218),
        is_dark: false,
    },
    StudioTheme {
        name: "One Dark Pro",
        bg: Rgb(40, 44, 52),
        gutter: Rgb(33, 37, 43),
        text: Rgb(171, 178, 191),
        tab_bar: Rgb(28, 31, 36),
        status: Rgb(33, 37, 43),
        accent: Rgb(97, 175, 239),
        is_dark: true,
    },
    StudioTheme {
        name: "Monokai Pro",
        bg: Rgb(39, 40, 34),
        gutter: Rgb(31, 32, 27),
        text: Rgb(248, 248, 242),
        tab_bar: Rgb(25, 26, 22),
        status: Rgb(31, 32, 27),
        accent: Rgb(166, 226, 46),
        is_dark: true,
    },
    StudioTheme {
        name: "Cyberpunk Neon",
        bg: Rgb(13, 12, 29),
        gutter: Rgb(9, 8, 22),
        text: Rgb(230, 245, 255),
        tab_bar: Rgb(7, 6, 16),
        status: Rgb(15, 12, 34),
        accent: Rgb(0, 240, 255),
        is_dark: true,
    },
    StudioTheme {
        name: "Matrix Emerald",
        bg: Rgb(11, 21, 16),
        gutter: Rgb(8, 16, 12),
        text: Rgb(209, 250, 229),
        tab_bar: Rgb(6, 12, 9),
        status: Rgb(8, 16, 12),
        accent: Rgb(16, 185, 129),
        is_dark: true,
    },
    StudioTheme {
        name: "Kanagawa Wave",
        bg: Rgb(31, 31, 40),
        gutter: Rgb(22, 22, 29),
        text: Rgb(220, 215, 186),
        tab_bar: Rgb(18, 18, 24),
        status: Rgb(22, 22, 29),
        accent: Rgb(126, 156, 216),
        is_dark: true,
    },
    StudioTheme {
        name: "Rose Pine",
        bg: Rgb(25, 23, 36),
        gutter: Rgb(31, 29, 46),
        text: Rgb(224, 222, 244),
        tab_bar: Rgb(20, 18, 30),
        status: Rgb(31, 29, 46),
        accent: Rgb(196, 167, 231),
        is_dark: true,
    },
    StudioTheme {
        name: "Rose Pine Dawn",
        bg: Rgb(250, 244, 237),
        gutter: Rgb(242, 233, 222),
        text: Rgb(87, 82, 121),
        tab_bar: Rgb(236, 226, 214),
        status: Rgb(242, 233, 222),
        accent: Rgb(144, 122, 169),
        is_dark: false,
    },
    StudioTheme {
        name: "Nightfox",
        bg: Rgb(25, 35, 48),
        gutter: Rgb(19, 26, 36),
        text: Rgb(205, 206, 207),
        tab_bar: Rgb(15, 21, 29),
        status: Rgb(19, 26, 36),
        accent: Rgb(130, 170, 255),
        is_dark: true,
    },
    StudioTheme {
        name: "Ayu Mirage",
        bg: Rgb(31, 36, 48),
        gutter: Rgb(23, 27, 36),
        text: Rgb(204, 202, 194),
        tab_bar: Rgb(19, 23, 31),
        status: Rgb(23, 27, 36),
        accent: Rgb(255, 204, 102),
        is_dark: true,
    },
    StudioTheme {
        name: "Everforest Dark",
        bg: Rgb(45, 53, 59),
        gutter: Rgb(35, 42, 46),
        text: Rgb(211, 198, 170),
        tab_bar: Rgb(30, 36, 40),
        status: Rgb(35, 42, 46),
        accent: Rgb(167, 192, 128),
        is_dark: true,
    },
    StudioTheme {
        name: "Oxocarbon Dark",
        bg: Rgb(22, 22, 22),
        gutter: Rgb(15, 15, 15),
        text: Rgb(242, 244, 248),
        tab_bar: Rgb(11, 11, 11),
        status: Rgb(15, 15, 15),
        accent: Rgb(255, 126, 182),
        is_dark: true,
    },
];

impl StudioTheme {
    pub fn by_index(idx: usize) -> &'static StudioTheme {
        ALL_THEMES
            .get(idx)
            .unwrap_or(&ALL_THEMES[DEFAULT_THEME_IDX])
    }

    pub fn card_rgb(&self) -> Rgb {
        if self.is_dark {
            self.gutter.blend(Rgb(255, 255, 255), 0.05)
        } else {
            self.bg.blend(Rgb(255, 255, 255), 0.65)
        }
    }

    pub fn muted_rgb(&self) -> Rgb {
        self.text.blend(self.bg, 0.38)
    }

    pub fn accent_fg_rgb(&self) -> Rgb {
        // Compute perceived luminance of accent to pick crisp white or dark text
        let lum = 0.299 * self.accent.0 as f64
            + 0.587 * self.accent.1 as f64
            + 0.114 * self.accent.2 as f64;
        if lum > 155.0 {
            Rgb(16, 18, 28)
        } else {
            Rgb(255, 255, 255)
        }
    }

    pub fn to_gtk_css(&self) -> String {
        let bg = self.bg.hex();
        let gutter = self.gutter.hex();
        let tab_bar = self.tab_bar.hex();
        let status = self.status.hex();
        let card = self.card_rgb().hex();
        let text = self.text.hex();
        let muted = self.muted_rgb().hex();
        let accent = self.accent.hex();
        let accent_fg = self.accent_fg_rgb().hex();
        let pill = self.accent.rgba(if self.is_dark { 0.22 } else { 0.14 });
        let pill_border = self.accent.rgba(0.55);
        let border = if self.is_dark {
            "rgba(255, 255, 255, 0.10)".to_string()
        } else {
            "rgba(15, 23, 42, 0.11)".to_string()
        };
        let hover_bg = if self.is_dark {
            "rgba(255, 255, 255, 0.07)".to_string()
        } else {
            "rgba(15, 23, 42, 0.055)".to_string()
        };
        let scroll_thumb = if self.is_dark {
            "rgba(255, 255, 255, 0.20)".to_string()
        } else {
            "rgba(15, 23, 42, 0.22)".to_string()
        };

        format!(
            r#"
            window, .reader-window {{
                background-color: {bg};
                color: {text};
                font-family: "Inter", "Figtree", "Noto Sans", sans-serif;
                font-size: 13px;
            }}

            menubar {{
                background-color: {gutter};
                background-image: none;
                color: {text};
                border-bottom: 1px solid {border};
                padding: 2px 6px;
                font-weight: 600;
            }}

            menubar > item {{
                background-color: transparent;
                background-image: none;
                padding: 4px 10px;
                border-radius: 6px;
                color: {text};
            }}

            menubar > item > label {{
                color: {text};
            }}

            menubar > item:hover, menubar > item:selected {{
                background-color: {accent};
                color: {accent_fg};
            }}

            menubar > item:hover > label, menubar > item:selected > label {{
                color: {accent_fg};
            }}

            popover.menu contents {{
                background-color: {card};
                color: {text};
                border: 1px solid {border};
                border-radius: 10px;
                padding: 4px;
            }}

            popover.menu modelbutton {{
                padding: 6px 12px;
                border-radius: 6px;
                color: {text};
            }}

            popover.menu modelbutton:hover {{
                background-color: {accent};
                color: {accent_fg};
            }}

            .studio-toolbar {{
                background-color: {gutter};
                border-bottom: 1px solid {border};
                padding: 5px 10px;
            }}

            .studio-tool-btn {{
                background-color: transparent;
                background-image: none;
                border: 1px solid transparent;
                border-radius: 8px;
                padding: 4px 9px;
                color: {text};
                box-shadow: none;
            }}

            .studio-tool-btn:hover {{
                background-color: {hover_bg};
                border-color: {border};
            }}

            .studio-tool-btn-active {{
                background-color: {pill};
                background-image: none;
                border: 1px solid {pill_border};
                border-radius: 8px;
                padding: 4px 9px;
                color: {accent};
                box-shadow: none;
            }}

            .tool-lbl {{
                font-size: 10.5px;
                font-weight: 600;
                color: {text};
            }}

            .tool-lbl-active {{
                font-size: 10.5px;
                font-weight: 700;
                color: {accent};
            }}

            .page-box, .zoom-badge {{
                background-color: {card};
                background-image: none;
                border: 1px solid {border};
                border-radius: 8px;
                padding: 2px 8px;
                color: {text};
                box-shadow: none;
                font-weight: 700;
                font-size: 12px;
            }}

            .zoom-badge:hover {{
                border-color: {accent};
                color: {accent};
            }}

            entry.page-entry {{
                background-color: transparent;
                background-image: none;
                border: none;
                box-shadow: none;
                outline: none;
                color: {text};
                font-weight: 700;
                font-size: 12px;
                min-height: 22px;
                padding: 0 2px;
            }}

            .search-bar {{
                background-color: {gutter};
                border-bottom: 1px solid {border};
                padding: 6px 12px;
            }}

            .search-pill {{
                background-color: {card};
                border: 1px solid {border};
                border-radius: 99px;
                padding: 0 10px;
                min-height: 32px;
            }}

            .search-pill:focus-within {{
                border-color: {accent};
            }}

            entry.studio-search {{
                background-color: transparent;
                background-image: none;
                border: none;
                box-shadow: none;
                outline: none;
                color: {text};
                min-height: 28px;
                font-size: 13px;
            }}

            .search-nav-btn {{
                background-color: {card};
                background-image: none;
                border: 1px solid {border};
                border-radius: 7px;
                padding: 3px 9px;
                color: {text};
                font-weight: 700;
                font-size: 12px;
            }}

            .search-nav-btn:hover {{
                border-color: {accent};
                color: {accent};
            }}

            .studio-sidebar {{
                background-color: {gutter};
            }}

            paned.studio-paned > separator {{
                min-width: 5px;
                background-color: {border};
                background-image: none;
            }}

            paned.studio-paned > separator:hover {{
                background-color: {accent};
            }}

            .annot-toolbar {{
                background-color: {gutter};
                border-bottom: 1px solid {border};
                padding: 4px 10px;
            }}

            button.annot-btn {{
                background-color: {card};
                background-image: none;
                border: 1px solid {border};
                border-radius: 7px;
                padding: 3px 8px;
                min-height: 26px;
                color: {text};
                font-size: 11.5px;
                font-weight: 700;
            }}

            button.annot-btn:hover {{
                border-color: {accent};
                color: {accent};
            }}

            button.annot-btn-active {{
                background-color: {pill};
                background-image: none;
                border: 1px solid {pill_border};
                border-radius: 7px;
                padding: 3px 8px;
                min-height: 26px;
                color: {accent};
                font-size: 11.5px;
                font-weight: 800;
            }}

            button.color-swatch {{
                min-width: 22px;
                min-height: 22px;
                padding: 0;
                border-radius: 99px;
                border: 2px solid {border};
                background-image: none;
            }}

            button.color-swatch-active {{
                min-width: 22px;
                min-height: 22px;
                padding: 0;
                border-radius: 99px;
                border: 2px solid {accent};
                box-shadow: 0 0 0 1px {text};
                background-image: none;
            }}

            button.swatch-0 {{ background-color: #ffe628; }}
            button.swatch-1 {{ background-color: #e53935; }}
            button.swatch-2 {{ background-color: #1e88e5; }}
            button.swatch-3 {{ background-color: #43a047; }}
            button.swatch-4 {{ background-color: #fb8c00; }}
            button.swatch-5 {{ background-color: #1e2024; }}

            .sidebar-tab-btn {{
                background-color: transparent;
                background-image: none;
                border: 1px solid transparent;
                border-radius: 8px;
                padding: 5px 10px;
                color: {muted};
                font-weight: 700;
                font-size: 12px;
            }}

            .sidebar-tab-btn-active {{
                background-color: {pill};
                background-image: none;
                border: 1px solid {pill_border};
                border-radius: 8px;
                padding: 5px 10px;
                color: {accent};
                font-weight: 800;
                font-size: 12px;
            }}

            listbox.sidebar-list, list.sidebar-list {{
                background-color: transparent;
                color: {text};
                padding: 4px;
            }}

            listbox.sidebar-list > row, list.sidebar-list > row {{
                background-color: transparent;
                border-radius: 7px;
                padding: 5px 8px;
                margin: 1px 2px;
                border: 1px solid transparent;
                color: {text};
            }}

            listbox.sidebar-list > row:hover, list.sidebar-list > row:hover {{
                background-color: {hover_bg};
            }}

            listbox.sidebar-list > row:selected, list.sidebar-list > row:selected {{
                background-color: {pill};
                border-color: {pill_border};
                color: {accent};
            }}

            /* Notebook Tabs */
            notebook.studio-notebook {{
                background-color: {bg};
            }}

            notebook.studio-notebook > header {{
                background-color: {tab_bar};
                border-bottom: 1px solid {border};
                padding: 3px 6px 0 6px;
            }}

            notebook.studio-notebook > header > tabs > tab {{
                background-color: transparent;
                border: 1px solid transparent;
                border-bottom: none;
                border-radius: 8px 8px 0 0;
                padding: 5px 10px;
                margin-right: 3px;
                color: {muted};
            }}

            notebook.studio-notebook > header > tabs > tab:hover {{
                background-color: {hover_bg};
                color: {text};
            }}

            notebook.studio-notebook > header > tabs > tab:checked {{
                background-color: {bg};
                border-color: {border};
                border-top: 2px solid {accent};
                color: {text};
                font-weight: 700;
            }}

            button.tab-close-btn {{
                background: transparent;
                border: none;
                border-radius: 5px;
                padding: 0 4px;
                min-width: 18px;
                min-height: 18px;
                color: {muted};
                font-size: 11px;
                font-weight: 700;
            }}

            button.tab-close-btn:hover {{
                background-color: {hover_bg};
                color: {accent};
            }}

            .studio-textview, textview.studio-textview text {{
                background-color: {bg};
                color: {text};
                font-family: "Inter", "Noto Sans", sans-serif;
                font-size: 14px;
            }}

            .studio-codeview, textview.studio-codeview text {{
                background-color: {bg};
                color: {text};
                font-family: "JetBrains Mono", "Fira Code", monospace;
                font-size: 13px;
            }}

            .welcome-card {{
                background-color: {card};
                border: 1px solid {border};
                border-radius: 14px;
                padding: 14px 18px;
            }}

            .welcome-title {{
                font-size: 25px;
                font-weight: 800;
                color: {text};
            }}

            .welcome-sub {{
                font-size: 13.5px;
                color: {muted};
            }}

            .welcome-cta {{
                background-color: {accent};
                background-image: none;
                color: {accent_fg};
                font-weight: 700;
                font-size: 13.5px;
                border-radius: 10px;
                padding: 10px 22px;
                border: none;
            }}

            .welcome-pill {{
                background-color: {card};
                border: 1px solid {border};
                border-radius: 8px;
                padding: 5px 11px;
                font-size: 11.5px;
                font-weight: 600;
                color: {muted};
            }}

            .muted-lbl {{
                color: {muted};
                font-size: 12px;
            }}

            .status-bar {{
                background-color: {status};
                border-top: 1px solid {border};
                padding: 5px 12px;
                font-size: 12px;
                color: {muted};
            }}

            .status-pill {{
                background-color: {pill};
                border: 1px solid {pill_border};
                border-radius: 99px;
                padding: 1px 9px;
                font-size: 11px;
                font-weight: 700;
                color: {accent};
            }}

            scrollbar slider {{
                min-width: 6px;
                min-height: 28px;
                border: none;
                margin: 2px;
                border-radius: 99px;
                background-color: {scroll_thumb};
            }}
            "#
        )
    }
}
