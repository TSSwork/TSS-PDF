use std::fs;
use std::path::Path;
use tempfile::TempDir;
use tss_checks::{ClamScanAdapter, DocumentChecker, MalwareScanner, OpeningDecision, ScanVerdict};
use tss_core::{ActionKind, IncompleteReason, TempJobStore};

#[test]
fn clamav_missing_definitions_reports_incomplete() {
    let tmp = TempDir::new().unwrap();
    let empty_db = tmp.path().join("empty-db");
    fs::create_dir_all(&empty_db).unwrap();
    let sample = tmp.path().join("sample.pdf");
    fs::write(&sample, b"%PDF-1.5\n%%EOF\n").unwrap();

    let adapter = ClamScanAdapter::with_database_dir(empty_db);
    let verdict = adapter.scan_file(&sample);
    assert!(matches!(
        verdict,
        ScanVerdict::Incomplete {
            reason: IncompleteReason::DefinitionsMissing,
            ..
        }
    ));
}

#[test]
fn clamav_real_local_definitions_checks_clean_pdf() {
    let adapter = ClamScanAdapter::system_default();
    if !adapter.has_usable_definitions() || !Path::new("/usr/bin/clamscan").exists() {
        // Environment without local ClamAV definitions; covered by missing_definitions test.
        return;
    }

    let tmp = TempDir::new().unwrap();
    let sample = tmp.path().join("clean.pdf");
    fs::write(&sample, b"%PDF-1.5\n1 0 obj<<>>endobj\n%%EOF\n").unwrap();

    let store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(adapter, store);
    let decision = checker
        .check_for_action(None, &sample, ActionKind::MergePdfs, None)
        .unwrap();
    assert!(
        matches!(decision, OpeningDecision::Permitted { .. }),
        "expected Permitted from local ClamAV, got {decision:?}"
    );
}
