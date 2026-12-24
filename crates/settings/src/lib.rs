use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;
use tss_core::DocumentFormat;
use tss_i18n::{Language, TextKey, t};

pub const CURRENT_SETTINGS_SCHEMA: u32 = 1;

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsCategory {
    GeneralAppearance,
    Library,
    ToolsSaving,
    DocumentChecks,
    OcrLanguages,
    ReceivePhone,
    PerformanceStorage,
    AboutUpdates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LibraryViewMode {
    #[default]
    List,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    #[default]
    FollowSystem,
    Standard,
    Larger,
    ExtraLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum InterfaceSize {
    Compact,
    #[default]
    Standard,
    Larger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ListDensity {
    Compact,
    #[default]
    Standard,
    Comfortable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppearanceSettings {
    pub ui_font: Option<String>, // None = System font
    pub ui_font_weight: String,
    pub text_size: TextSize,
    pub interface_size: InterfaceSize,
    pub list_density: ListDensity,
    pub theme: ThemeMode,
    pub accent_color: String,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            ui_font: None,
            ui_font_weight: "Regular".to_string(),
            text_size: TextSize::FollowSystem,
            interface_size: InterfaceSize::Standard,
            list_density: ListDensity::Standard,
            theme: ThemeMode::System,
            accent_color: "default".to_string(),
        }
    }
}

impl AppearanceSettings {
    /// Checks whether the saved UI font is available among installed fonts;
    /// falls back to System font with a warning label if missing.
    pub fn resolved_font<'a>(&'a self, installed_fonts: &[String]) -> (&'a str, Option<String>) {
        match &self.ui_font {
            None => ("System font", None),
            Some(family) => {
                if installed_fonts
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case(family))
                {
                    (family.as_str(), None)
                } else {
                    (
                        "System font",
                        Some(format!("Font unavailable · Using system font ({family})")),
                    )
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub schema_version: u32,
    pub first_launch_completed: bool,
    pub language: Language,
    pub default_library_view: LibraryViewMode,
    pub restore_library_layout: bool,
    pub show_details_pane: bool,
    pub show_preview_page_controls: bool,
    pub appearance: AppearanceSettings,
    // Library
    pub discovered_formats: HashSet<DocumentFormat>,
    pub refresh_in_background: bool,
    pub remember_view_per_location: bool,
    pub show_available_thumbnails_in_grid: bool,
    pub remember_recent_activity: bool,
    // Tools & Saving
    pub hidden_tools: HashSet<String>,
    pub fixed_save_folder: Option<PathBuf>,
    pub remember_last_save_folder: bool,
    pub last_save_folder: Option<PathBuf>,
    pub remember_tool_options: bool,
    // OCR Languages
    pub default_ocr_languages: Vec<String>,
    // Receive from phone
    pub show_receive_from_phone: bool,
    // Performance & Storage
    pub limit_background_work: bool,
    pub keep_previews_between_sessions: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let mut discovered_formats = HashSet::new();
        discovered_formats.insert(DocumentFormat::Pdf);
        Self {
            schema_version: CURRENT_SETTINGS_SCHEMA,
            first_launch_completed: false,
            language: Language::English,
            default_library_view: LibraryViewMode::List,
            restore_library_layout: true,
            show_details_pane: true,
            show_preview_page_controls: true,
            appearance: AppearanceSettings::default(),
            discovered_formats,
            refresh_in_background: true,
            remember_view_per_location: false,
            show_available_thumbnails_in_grid: false,
            remember_recent_activity: false,
            hidden_tools: HashSet::new(),
            fixed_save_folder: None,
            remember_last_save_folder: false,
            last_save_folder: None,
            remember_tool_options: false,
            default_ocr_languages: vec!["eng".to_string()],
            show_receive_from_phone: true,
            limit_background_work: true,
            keep_previews_between_sessions: false,
        }
    }
}

impl Settings {
    /// Resolves suggested save folder per spec:
    /// fixed folder -> last folder (if remembered) -> writable shared source folder -> documents_dir.
    pub fn resolve_suggested_save_folder(
        &self,
        source_folders: &[PathBuf],
        documents_dir: &Path,
    ) -> PathBuf {
        if let Some(fixed) = &self.fixed_save_folder
            && fixed.is_dir()
        {
            return fixed.clone();
        }
        if self.remember_last_save_folder
            && let Some(last) = &self.last_save_folder
            && last.is_dir()
        {
            return last.clone();
        }
        if !source_folders.is_empty() {
            let first = &source_folders[0];
            if source_folders.iter().all(|f| f == first) && first.is_dir() {
                return first.clone();
            }
        }
        documents_dir.to_path_buf()
    }

    /// Restores only the preferences on a single Settings category page and returns
    /// the previous snapshot so the UI can offer Undo.
    pub fn restore_page_defaults(&mut self, category: SettingsCategory) -> Settings {
        let undo_snapshot = self.clone();
        let def = Settings::default();
        match category {
            SettingsCategory::GeneralAppearance => {
                self.default_library_view = def.default_library_view;
                self.restore_library_layout = def.restore_library_layout;
                self.show_details_pane = def.show_details_pane;
                self.show_preview_page_controls = def.show_preview_page_controls;
                self.appearance = def.appearance;
            }
            SettingsCategory::Library => {
                self.discovered_formats = def.discovered_formats;
                self.refresh_in_background = def.refresh_in_background;
                self.remember_view_per_location = def.remember_view_per_location;
                self.show_available_thumbnails_in_grid = def.show_available_thumbnails_in_grid;
                self.remember_recent_activity = def.remember_recent_activity;
            }
            SettingsCategory::ToolsSaving => {
                self.hidden_tools = def.hidden_tools;
                self.fixed_save_folder = def.fixed_save_folder;
                self.remember_last_save_folder = def.remember_last_save_folder;
                self.remember_tool_options = def.remember_tool_options;
            }
            SettingsCategory::OcrLanguages => {
                self.default_ocr_languages = def.default_ocr_languages;
            }
            SettingsCategory::ReceivePhone => {
                self.show_receive_from_phone = def.show_receive_from_phone;
            }
            SettingsCategory::PerformanceStorage => {
                self.limit_background_work = def.limit_background_work;
                self.keep_previews_between_sessions = def.keep_previews_between_sessions;
            }
            SettingsCategory::DocumentChecks | SettingsCategory::AboutUpdates => {}
        }
        undo_snapshot
    }
}

/// Separate per-user recent activity & per-location view store so clearing recents
/// never touches preferences, catalog, tags, or installed packs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionActivityStore {
    pub recent_files: Vec<PathBuf>,
    pub search_history: Vec<String>,
    pub per_location_views: HashMap<PathBuf, LibraryViewMode>,
}

impl SessionActivityStore {
    pub fn clear_recent_activity(&mut self) {
        self.recent_files.clear();
        self.search_history.clear();
    }

    pub fn forget_saved_views(&mut self) {
        self.per_location_views.clear();
    }
}

/// Persistent per-OS-user settings file with atomic write and backup before migration.
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Result<Settings, SettingsError> {
        if !self.path.exists() {
            return Ok(Settings::default());
        }
        let raw = fs::read_to_string(&self.path)?;
        let value: serde_json::Value = serde_json::from_str(&raw)?;
        let file_version = value
            .get("schema_version")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;
        if file_version != CURRENT_SETTINGS_SCHEMA {
            // Back up before migrating so failure leaves prior data recoverable.
            let backup = self.path.with_extension("json.bak");
            let _ = fs::copy(&self.path, backup);
        }
        let mut settings: Settings = serde_json::from_value(value).unwrap_or_default();
        settings.schema_version = CURRENT_SETTINGS_SCHEMA;
        Ok(settings)
    }

    pub fn save(&self, settings: &Settings) -> Result<(), SettingsError> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(settings)?;
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingSearchResult {
    pub id: &'static str,
    pub category: SettingsCategory,
    pub label: String,
    pub category_label: String,
}

struct SettingEntry {
    id: &'static str,
    category: SettingsCategory,
    category_key: TextKey,
    label_en: &'static str,
    aliases: &'static [&'static str],
}

const SETTINGS_INDEX: &[SettingEntry] = &[
    SettingEntry {
        id: "app_language",
        category: SettingsCategory::GeneralAppearance,
        category_key: TextKey::SettingsGeneralAppearance,
        label_en: "App language",
        aliases: &[
            "language",
            "sinhala",
            "tamil",
            "english",
            "locale",
            "භාෂාව",
            "மொழி",
        ],
    },
    SettingEntry {
        id: "ui_font",
        category: SettingsCategory::GeneralAppearance,
        category_key: TextKey::SettingsGeneralAppearance,
        label_en: "UI font",
        aliases: &["font", "typeface", "typography", "family", "weight"],
    },
    SettingEntry {
        id: "text_size",
        category: SettingsCategory::GeneralAppearance,
        category_key: TextKey::SettingsGeneralAppearance,
        label_en: "Text size",
        aliases: &["bigger text", "font size", "larger text", "zoom", "scale"],
    },
    SettingEntry {
        id: "theme",
        category: SettingsCategory::GeneralAppearance,
        category_key: TextKey::SettingsGeneralAppearance,
        label_en: "Theme",
        aliases: &["dark mode", "light mode", "appearance", "accent", "color"],
    },
    SettingEntry {
        id: "discovered_formats",
        category: SettingsCategory::Library,
        category_key: TextKey::SettingsLibrary,
        label_en: "Discovered file types",
        aliases: &["word", "excel", "powerpoint", "jpeg", "html", "file types"],
    },
    SettingEntry {
        id: "recent_activity",
        category: SettingsCategory::Library,
        category_key: TextKey::SettingsLibrary,
        label_en: "Remember recent activity",
        aliases: &["recent folders", "history", "clear recent", "privacy"],
    },
    SettingEntry {
        id: "import_definitions",
        category: SettingsCategory::DocumentChecks,
        category_key: TextKey::SettingsDocumentChecks,
        label_en: "Import definition update",
        aliases: &[
            "malware definitions",
            "clamav",
            "virus",
            "usb",
            "antivirus",
            "scanner",
        ],
    },
    SettingEntry {
        id: "ocr_packs",
        category: SettingsCategory::OcrLanguages,
        category_key: TextKey::SettingsOcrLanguages,
        label_en: "OCR language packs",
        aliases: &[
            "tesseract",
            "sinhala ocr",
            "tamil ocr",
            "english ocr",
            "traineddata",
        ],
    },
    SettingEntry {
        id: "receive_phone",
        category: SettingsCategory::ReceivePhone,
        category_key: TextKey::SettingsReceivePhone,
        label_en: "Show Receive PDF from phone",
        aliases: &["qr", "phone", "mobile", "wireless", "cable"],
    },
    SettingEntry {
        id: "clear_previews",
        category: SettingsCategory::PerformanceStorage,
        category_key: TextKey::SettingsPerformanceStorage,
        label_en: "Clear previews",
        aliases: &["cache", "thumbnails", "storage", "disk space"],
    },
    SettingEntry {
        id: "about_updates",
        category: SettingsCategory::AboutUpdates,
        category_key: TextKey::SettingsAboutUpdates,
        label_en: "About & Updates",
        aliases: &[
            "version",
            "release notes",
            "downloads",
            "update",
            "offline update",
        ],
    },
];

/// Search Settings across all 8 categories, matching translated category labels,
/// setting names, and English aliases even when Sinhala or Tamil UI is active.
pub fn search_settings(query: &str, lang: Language) -> Vec<SettingSearchResult> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    SETTINGS_INDEX
        .iter()
        .filter(|entry| {
            let cat_label = t(lang, entry.category_key).to_ascii_lowercase();
            entry.label_en.to_ascii_lowercase().contains(&q)
                || cat_label.contains(&q)
                || entry
                    .aliases
                    .iter()
                    .any(|a| a.to_ascii_lowercase().contains(&q))
        })
        .map(|entry| SettingSearchResult {
            id: entry.id,
            category: entry.category,
            label: entry.label_en.to_string(),
            category_label: t(lang, entry.category_key).to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn settings_search_matches_english_aliases_in_sinhala_and_tamil() {
        let si_res = search_settings("malware definitions", Language::Sinhala);
        assert_eq!(si_res.len(), 1);
        assert_eq!(si_res[0].id, "import_definitions");

        let ta_res = search_settings("bigger text", Language::Tamil);
        assert_eq!(ta_res.len(), 1);
        assert_eq!(ta_res[0].id, "text_size");

        let hist = search_settings("recent folders", Language::English);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].id, "recent_activity");
    }

    #[test]
    fn settings_reset_and_undo_preserve_other_categories() {
        let mut s = Settings::default();
        s.appearance.theme = ThemeMode::Dark;
        s.appearance.ui_font = Some("Noto Sans".to_string());
        s.show_receive_from_phone = false;

        let undo = s.restore_page_defaults(SettingsCategory::GeneralAppearance);
        assert_eq!(s.appearance.theme, ThemeMode::System);
        assert_eq!(s.appearance.ui_font, None);
        // Other category untouched:
        assert!(!s.show_receive_from_phone);

        // Undo restores changed settings:
        s = undo;
        assert_eq!(s.appearance.theme, ThemeMode::Dark);
    }

    #[test]
    fn missing_font_falls_back_to_system_font_with_notice() {
        let mut s = Settings::default();
        s.appearance.ui_font = Some("MissingCustomFont".to_string());
        let installed = vec!["Noto Sans".to_string(), "DejaVu Sans".to_string()];
        let (family, notice) = s.appearance.resolved_font(&installed);
        assert_eq!(family, "System font");
        assert!(notice.unwrap().contains("Font unavailable"));
    }

    #[test]
    fn settings_store_persists_and_backs_up_on_schema_change() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("settings.json");
        let store = SettingsStore::new(path.clone());

        let s = Settings {
            language: Language::Sinhala,
            first_launch_completed: true,
            ..Default::default()
        };
        store.save(&s).unwrap();

        let loaded = store.load().unwrap();
        assert_eq!(loaded.language, Language::Sinhala);
        assert!(loaded.first_launch_completed);

        // Simulate older schema version -> load creates .json.bak before migrating.
        fs::write(&path, r#"{"schema_version": 0, "language": "tamil"}"#).unwrap();
        let _migrated = store.load().unwrap();
        assert!(path.with_extension("json.bak").exists());
    }
}
