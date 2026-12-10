// ============================================================================
// config.rs — Persistent User Settings & Recent Documents
// ============================================================================

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::pdfium::PaperMode;
use crate::themes::DEFAULT_THEME_IDX;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReaderConfig {
    #[serde(default = "default_theme")]
    pub theme_idx: usize,
    #[serde(default = "default_paper")]
    pub paper_mode: PaperMode,
    #[serde(default = "default_true")]
    pub show_sidebar: bool,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: i32,
    #[serde(default = "default_true")]
    pub continuous_scroll: bool,
    #[serde(default)]
    pub recent_files: Vec<PathBuf>,
    #[serde(default)]
    pub last_folder: Option<PathBuf>,
}

fn default_theme() -> usize {
    DEFAULT_THEME_IDX
}
fn default_paper() -> PaperMode {
    PaperMode::Original
}
fn default_true() -> bool {
    true
}
fn default_sidebar_width() -> i32 {
    220
}

impl Default for ReaderConfig {
    fn default() -> Self {
        Self {
            theme_idx: DEFAULT_THEME_IDX,
            paper_mode: PaperMode::Original,
            show_sidebar: true,
            sidebar_width: 220,
            continuous_scroll: true,
            recent_files: Vec::new(),
            last_folder: None,
        }
    }
}

impl ReaderConfig {
    fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("studio-reader-v2").join("config.json"))
    }

    pub fn load() -> Self {
        let Some(p) = Self::path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&p) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = Self::path() else {
            return;
        };
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(&p, json);
        }
    }

    pub fn push_recent(&mut self, path: PathBuf) {
        self.recent_files.retain(|x| x != &path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(15);
        self.save();
    }
}
