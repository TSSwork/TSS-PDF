use std::fs;
use std::path::Path;
use tempfile::TempDir;
use tss_catalog::Catalog;
use tss_checks::{DocumentChecker, MalwareScanner, ScanVerdict};
use tss_core::{CheckConfigIdentity, TempJobStore};
use tss_engines::{DefaultPdfEngine, PdfEngine, create_sample_pdf};
use tss_ui::{AppController, AppScreen, OrganizeMode};

struct CleanScanner;

impl MalwareScanner for CleanScanner {
    fn config_identity(&self) -> CheckConfigIdentity {
        CheckConfigIdentity {
            engine_name: "test-clamav".to_string(),
            engine_version: "1.4.0".to_string(),
            definitions_version: "2026.12.24".to_string(),
            definitions_date: None,
            config_hash: "default".to_string(),
        }
    }

    fn scan_file(&self, _path: &Path) -> ScanVerdict {
        ScanVerdict::Clean {
            definitions_outdated: false,
        }
    }
}

/// Test 5 · Connect the UI:
/// Staff can start from two checked files or from Tools -> Merge PDFs.
/// They can see checks, change order, save, return to the same Library context,
/// and find the saved copy after refresh.
#[test]
fn tdd_5_ui_checked_merge_and_tools_launcher_restore_library_context() {
    let tmp = TempDir::new().unwrap();
    let docs_dir = tmp.path().join("library");
    fs::create_dir_all(&docs_dir).unwrap();
    let pdf_a = docs_dir.join("A.pdf");
    let pdf_b = docs_dir.join("B.pdf");
    create_sample_pdf(&pdf_a, &["A-1", "A-2"]).unwrap();
    create_sample_pdf(&pdf_b, &["B-1"]).unwrap();

    let db_path = tmp.path().join("catalog.sqlite");
    let mut catalog = Catalog::open(&db_path).unwrap();
    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(CleanScanner, temp_store.clone());
    let engine = DefaultPdfEngine;

    let mut ui = AppController::new();
    ui.add_location(&mut catalog, &docs_dir).unwrap();
    assert_eq!(ui.documents.len(), 2);

    // Preserve Library context across Merge -> Back to Library.
    ui.library.search_query = "pdf".to_string();
    ui.library.scroll_offset = 12;
    ui.toggle_check(&pdf_a);
    ui.toggle_check(&pdf_b);

    // Route 1: start from two checked files.
    ui.open_merge_from_checked().unwrap();
    assert_eq!(ui.screen, AppScreen::OrganizeWorkspace(OrganizeMode::Merge));
    ui.reorder_merge_move_earlier(1); // B before A
    ui.run_merge(&mut catalog, &checker, &engine, &temp_store, &[])
        .unwrap();

    let saved_copy = docs_dir.join("merged-from-checked.pdf");
    ui.save_prepared_merge(&saved_copy).unwrap();

    // Return to Library and verify context is restored.
    ui.back_to_library();
    assert_eq!(ui.screen, AppScreen::Library);
    assert_eq!(ui.library.search_query, "pdf");
    assert_eq!(ui.library.scroll_offset, 12);

    // Refresh Library and find the newly saved copy.
    ui.refresh_location(&mut catalog, &docs_dir).unwrap();
    let saved_copy_canon = fs::canonicalize(&saved_copy).unwrap();
    assert!(ui.documents.iter().any(|d| d.path == saved_copy_canon));

    let info = engine.validate_pdf(&saved_copy).unwrap();
    assert_eq!(info.page_count, 3);
    assert!(info.page_texts[0].contains("B-1"));

    // Route 2: start from Tools -> Merge PDFs with picked files.
    ui.open_merge_from_tools_launcher(vec![pdf_a.clone(), pdf_b.clone()]);
    assert_eq!(ui.screen, AppScreen::OrganizeWorkspace(OrganizeMode::Merge));
    ui.run_merge(&mut catalog, &checker, &engine, &temp_store, &[])
        .unwrap();
    let saved_copy_2 = docs_dir.join("merged-from-tools.pdf");
    ui.save_prepared_merge(&saved_copy_2).unwrap();
    ui.back_to_library();
    ui.refresh_location(&mut catalog, &docs_dir).unwrap();
    let saved_copy_2_canon = fs::canonicalize(&saved_copy_2).unwrap();
    assert!(ui.documents.iter().any(|d| d.path == saved_copy_2_canon));
}
