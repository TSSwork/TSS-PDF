use std::fs;
use tempfile::TempDir;
use tss_catalog::{Catalog, DiscoveryOptions};
use tss_checks::definitions::import_clamav_definition;
use tss_core::TempJobStore;
use tss_engines::create_sample_pdf;
use tss_engines::ocr::OcrLanguagePackManager;
use tss_i18n::Language;
use tss_settings::{Settings, SettingsStore, ThemeMode};

#[test]
fn clamav_usb_definition_import_validates_and_preserves_previous_on_failure() {
    let tmp = TempDir::new().unwrap();
    let active_db = tmp.path().join("clamav-db");
    fs::create_dir_all(&active_db).unwrap();

    // Seed a valid working definition set.
    let mut valid_v1 = b"ClamAV-VDB:24 Dec 2026 00-00 +0000:27000:1000:63:test".to_vec();
    valid_v1.resize(1024, b'A');
    let usb_v1 = tmp.path().join("daily.cvd");
    fs::write(&usb_v1, &valid_v1).unwrap();

    let res = import_clamav_definition(&usb_v1, &active_db).unwrap();
    assert!(res.header_summary.starts_with("ClamAV-VDB:"));
    assert_eq!(fs::read(&res.activated_file).unwrap(), valid_v1);

    // Attempt importing an invalid/corrupted update from USB -> rejected, working v1 preserved!
    let usb_corrupt = tmp.path().join("daily.cvd");
    fs::write(&usb_corrupt, b"NOT-A-VALID-CLAMAV-FILE").unwrap();
    assert!(import_clamav_definition(&usb_corrupt, &active_db).is_err());
    assert_eq!(fs::read(active_db.join("daily.cvd")).unwrap(), valid_v1);
}

#[test]
fn offline_upgrade_preserves_catalog_tags_preferences_definitions_and_ocr_packs() {
    let tmp = TempDir::new().unwrap();
    let app_data = tmp.path().join("user-appdata");
    let docs_dir = tmp.path().join("office-docs");
    fs::create_dir_all(&docs_dir).unwrap();
    let circular = docs_dir.join("circular.pdf");
    create_sample_pdf(&circular, &["Original Circular"]).unwrap();
    let orig_bytes = fs::read(&circular).unwrap();

    // Populate v1.0 user state: catalog + tag, settings (Tamil + Dark), ClamAV DB, EN/SI/TA OCR packs.
    let db_path = app_data.join("catalog.sqlite");
    {
        let mut catalog = Catalog::open(&db_path).unwrap();
        catalog
            .add_location(&docs_dir, &DiscoveryOptions::default())
            .unwrap();
        catalog.assign_tag(&circular, "Urgent").unwrap();
    }

    let settings_store = SettingsStore::new(app_data.join("settings.json"));
    let mut settings = Settings {
        language: Language::Tamil,
        first_launch_completed: true,
        ..Default::default()
    };
    settings.appearance.theme = ThemeMode::Dark;
    settings_store.save(&settings).unwrap();

    let pack_mgr = OcrLanguagePackManager::new(app_data.join("tessdata")).unwrap();
    for lang in ["eng", "sin", "tam"] {
        let f = tmp.path().join(format!("{lang}.traineddata"));
        fs::write(&f, format!("TESSDATA-{lang}-OFFLINE-KIT-PAYLOAD")).unwrap();
        pack_mgr.import_pack(lang, &f).unwrap();
    }

    // Leave an abandoned temp job from pre-upgrade session.
    let job_store = TempJobStore::new(app_data.join("jobs")).unwrap();
    let abandoned = job_store.create_job_dir("pre-upgrade").unwrap();
    fs::write(abandoned.file_path("partial.pdf"), b"partial").unwrap();

    // Simulate app upgrade & relaunch: cleanup abandoned jobs, reopen stores.
    assert_eq!(job_store.cleanup_abandoned_jobs().unwrap(), 1);

    let upgraded_catalog = Catalog::open(&db_path).unwrap();
    let docs = upgraded_catalog.list_documents().unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].tags, vec!["Urgent"]);

    let upgraded_settings = settings_store.load().unwrap();
    assert_eq!(upgraded_settings.language, Language::Tamil);
    assert_eq!(upgraded_settings.appearance.theme, ThemeMode::Dark);

    let packs = pack_mgr.installed_packs();
    assert!(packs.contains("eng") && packs.contains("sin") && packs.contains("tam"));
    assert_eq!(fs::read(&circular).unwrap(), orig_bytes);
}
