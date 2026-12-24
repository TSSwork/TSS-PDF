use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tss_catalog::{Catalog, DiscoveryOptions};
use tss_checks::{
    DocumentChecker, MalwareScanner, OneTimeConfirmation, OpeningDecision, ScanVerdict,
};
use tss_core::{ActionKind, CheckConfigIdentity, CheckStatus, IncompleteReason, TempJobStore};
use tss_engines::{DefaultPdfEngine, PdfEngine, create_sample_pdf};
use tss_workflows::{MergeSession, WorkflowError};

/// Deterministic test scanner for exercising clean, threat, incomplete, and reuse branches.
#[derive(Clone)]
struct ControlledScanner {
    config: CheckConfigIdentity,
    verdicts_by_name: Arc<Mutex<HashMap<String, ScanVerdict>>>,
    scan_calls: Arc<Mutex<Vec<PathBuf>>>,
}

impl ControlledScanner {
    fn new() -> Self {
        Self {
            config: CheckConfigIdentity {
                engine_name: "controlled-clamav".to_string(),
                engine_version: "1.4.0".to_string(),
                definitions_version: "2026.12.24".to_string(),
                definitions_date: None,
                config_hash: "default".to_string(),
            },
            verdicts_by_name: Arc::new(Mutex::new(HashMap::new())),
            scan_calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn set_verdict(&self, filename: &str, verdict: ScanVerdict) {
        self.verdicts_by_name
            .lock()
            .unwrap()
            .insert(filename.to_string(), verdict);
    }

    fn scan_count(&self) -> usize {
        self.scan_calls.lock().unwrap().len()
    }
}

impl MalwareScanner for ControlledScanner {
    fn config_identity(&self) -> CheckConfigIdentity {
        self.config.clone()
    }

    fn scan_file(&self, path: &Path) -> ScanVerdict {
        self.scan_calls.lock().unwrap().push(path.to_path_buf());
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if let Some(v) = self.verdicts_by_name.lock().unwrap().get(name) {
            return v.clone();
        }
        ScanVerdict::Clean {
            definitions_outdated: false,
        }
    }
}

/// Test 1 · Discover:
/// Add a fixture folder containing two PDFs and an unsupported file.
/// Both PDFs become visible before content checks run.
/// Reopening the catalog preserves the entries and adding the same location creates no duplicate rows.
#[test]
fn tdd_1_discover_folder_and_preserve_catalog() {
    let tmp = TempDir::new().unwrap();
    let docs_dir = tmp.path().join("fixtures");
    fs::create_dir_all(&docs_dir).unwrap();

    let pdf_a = docs_dir.join("A.pdf");
    let pdf_b = docs_dir.join("B.pdf");
    let notes = docs_dir.join("notes.txt");
    create_sample_pdf(&pdf_a, &["A-Page-1", "A-Page-2"]).unwrap();
    create_sample_pdf(&pdf_b, &["B-Page-1"]).unwrap();
    fs::write(&notes, "unsupported plain text").unwrap();

    let db_path = tmp.path().join("catalog.sqlite");
    {
        let mut catalog = Catalog::open(&db_path).unwrap();
        let (_source, report) = catalog
            .add_location(&docs_dir, &DiscoveryOptions::default())
            .unwrap();
        assert_eq!(report.discovered, 2);

        let docs = catalog.list_documents().unwrap();
        assert_eq!(docs.len(), 2);
        assert!(
            docs.iter()
                .all(|d| d.check_status == CheckStatus::NotChecked)
        );

        // Adding the same location again creates no duplicate rows.
        let (_source2, _report2) = catalog
            .add_location(&docs_dir, &DiscoveryOptions::default())
            .unwrap();
        assert_eq!(catalog.list_documents().unwrap().len(), 2);
        assert_eq!(catalog.list_sources().unwrap().len(), 1);
    }

    // Reopening the catalog preserves entries.
    let reopened = Catalog::open(&db_path).unwrap();
    let docs = reopened.list_documents().unwrap();
    assert_eq!(docs.len(), 2);
}

/// Test 2 · Gate access:
/// A blocked input never reaches a worker.
/// An incomplete check leaves the operation waiting until the user confirms the named action or cancels.
/// Replacing the source cannot silently reuse an earlier decision or cause the worker to read bytes
/// other than the permitted version.
#[test]
fn tdd_2_gate_access_threat_incomplete_and_changed_file() {
    let tmp = TempDir::new().unwrap();
    let docs_dir = tmp.path().join("docs");
    fs::create_dir_all(&docs_dir).unwrap();
    let pdf_a = docs_dir.join("A.pdf");
    let pdf_b = docs_dir.join("B.pdf");
    create_sample_pdf(&pdf_a, &["A-1"]).unwrap();
    create_sample_pdf(&pdf_b, &["B-1"]).unwrap();

    let db_path = tmp.path().join("catalog.sqlite");
    let mut catalog = Catalog::open(&db_path).unwrap();
    catalog
        .add_location(&docs_dir, &DiscoveryOptions::default())
        .unwrap();

    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let scanner = ControlledScanner::new();
    scanner.set_verdict(
        "A.pdf",
        ScanVerdict::Threat {
            threat_name: "Eicar-Signature".to_string(),
        },
    );
    let checker = DocumentChecker::new(scanner.clone(), temp_store.clone());
    let engine = DefaultPdfEngine;

    // 2a. Blocked threat never reaches the merge worker.
    let mut session = MergeSession::new(vec![pdf_a.clone(), pdf_b.clone()]);
    let err = session
        .check_and_prepare(Some(&mut catalog), &checker, &engine, &temp_store, &[])
        .unwrap_err();
    assert!(matches!(err, WorkflowError::ThreatBlocked { .. }));

    // 2b. Incomplete check on a separate file waits for named one-time confirmation.
    let pdf_c = docs_dir.join("C.pdf");
    create_sample_pdf(&pdf_c, &["C-1"]).unwrap();
    catalog
        .refresh_location(&docs_dir, &DiscoveryOptions::default())
        .unwrap();
    scanner.set_verdict(
        "C.pdf",
        ScanVerdict::Incomplete {
            reason: IncompleteReason::Timeout,
            detail: "scan timed out".to_string(),
        },
    );
    let mut session2 = MergeSession::new(vec![pdf_c.clone(), pdf_b.clone()]);
    let err2 = session2
        .check_and_prepare(Some(&mut catalog), &checker, &engine, &temp_store, &[])
        .unwrap_err();
    let sha = match err2 {
        WorkflowError::ConfirmationRequired { sha256, action, .. } => {
            assert_eq!(action, "Merge PDFs");
            sha256
        }
        other => panic!("expected ConfirmationRequired, got {other:?}"),
    };

    // Wrong action confirmation does not unlock MergePdfs.
    let wrong_conf = OneTimeConfirmation {
        file_sha256: sha.clone(),
        action: ActionKind::Preview,
    };
    let err_wrong = session2
        .check_and_prepare(
            Some(&mut catalog),
            &checker,
            &engine,
            &temp_store,
            &[wrong_conf],
        )
        .unwrap_err();
    assert!(matches!(
        err_wrong,
        WorkflowError::ConfirmationRequired { .. }
    ));

    // Matching named confirmation proceeds once, and does NOT store a clean check in catalog.
    let ok_conf = OneTimeConfirmation {
        file_sha256: sha.clone(),
        action: ActionKind::MergePdfs,
    };
    let prepared = session2
        .check_and_prepare(
            Some(&mut catalog),
            &checker,
            &engine,
            &temp_store,
            &[ok_conf],
        )
        .unwrap();
    assert_eq!(prepared.page_count, 2);
    let rec_c = catalog.get_document_by_path(&pdf_c).unwrap().unwrap();
    assert!(matches!(rec_c.check_status, CheckStatus::Incomplete { .. }));
    prepared.discard();

    // 2c. Clean check is reused for identical bytes, but invalidated when the file is replaced.
    scanner.set_verdict(
        "C.pdf",
        ScanVerdict::Clean {
            definitions_outdated: false,
        },
    );
    let before_scans = scanner.scan_count();
    let d1 = checker
        .check_for_action(Some(&mut catalog), &pdf_c, ActionKind::MergePdfs, None)
        .unwrap();
    assert!(matches!(
        d1,
        OpeningDecision::Permitted {
            reused_previous_check: false,
            ..
        }
    ));
    assert_eq!(scanner.scan_count(), before_scans + 1);

    // Same bytes -> reused without invoking scanner again.
    let d2 = checker
        .check_for_action(Some(&mut catalog), &pdf_c, ActionKind::MergePdfs, None)
        .unwrap();
    assert!(matches!(
        d2,
        OpeningDecision::Permitted {
            reused_previous_check: true,
            ..
        }
    ));
    assert_eq!(scanner.scan_count(), before_scans + 1);

    // Replace C.pdf with different content -> must re-scan, cannot reuse earlier decision.
    create_sample_pdf(&pdf_c, &["C-REPLACED-1", "C-REPLACED-2"]).unwrap();
    let d3 = checker
        .check_for_action(Some(&mut catalog), &pdf_c, ActionKind::MergePdfs, None)
        .unwrap();
    assert!(matches!(
        d3,
        OpeningDecision::Permitted {
            reused_previous_check: false,
            ..
        }
    ));
    assert_eq!(scanner.scan_count(), before_scans + 2);
}

/// Test 3 · Merge:
/// With identifiable two-page A.pdf and one-page B.pdf, choosing B before A produces
/// the expected three pages in that order. Validate output and verify originals are unchanged.
#[test]
fn tdd_3_merge_reordered_b_before_a_and_preserve_originals() {
    let tmp = TempDir::new().unwrap();
    let docs_dir = tmp.path().join("docs");
    fs::create_dir_all(&docs_dir).unwrap();
    let pdf_a = docs_dir.join("A.pdf");
    let pdf_b = docs_dir.join("B.pdf");
    create_sample_pdf(&pdf_a, &["ALPHA-PAGE-1", "ALPHA-PAGE-2"]).unwrap();
    create_sample_pdf(&pdf_b, &["BETA-PAGE-1"]).unwrap();

    let orig_a = fs::read(&pdf_a).unwrap();
    let orig_b = fs::read(&pdf_b).unwrap();

    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(ControlledScanner::new(), temp_store.clone());
    let engine = DefaultPdfEngine;

    let mut session = MergeSession::new(vec![pdf_a.clone(), pdf_b.clone()]);
    session.move_earlier(1); // Put B before A
    assert_eq!(session.ordered_sources, vec![pdf_b.clone(), pdf_a.clone()]);

    let mut prepared = session
        .check_and_prepare(None, &checker, &engine, &temp_store, &[])
        .unwrap();
    assert_eq!(prepared.page_count, 3);

    let out_path = docs_dir.join("B-then-A.pdf");
    prepared.save_as(&out_path).unwrap();

    let info = engine.validate_pdf(&out_path).unwrap();
    assert_eq!(info.page_count, 3);
    assert!(info.page_texts[0].contains("BETA-PAGE-1"));
    assert!(info.page_texts[1].contains("ALPHA-PAGE-1"));
    assert!(info.page_texts[2].contains("ALPHA-PAGE-2"));

    // Originals are byte-for-byte unchanged.
    assert_eq!(fs::read(&pdf_a).unwrap(), orig_a);
    assert_eq!(fs::read(&pdf_b).unwrap(), orig_b);
}

/// Test 4 · Save and recover:
/// Cancelling Save As creates no output file or new catalog entry, leaves sources unchanged,
/// and permits a later save. A write failure preserves the prepared result.
/// The app rejects saving over an input and leaves no partial result visible.
#[test]
fn tdd_4_save_cancel_write_failure_and_reject_overwrite_input() {
    let tmp = TempDir::new().unwrap();
    let docs_dir = tmp.path().join("docs");
    fs::create_dir_all(&docs_dir).unwrap();
    let pdf_a = docs_dir.join("A.pdf");
    let pdf_b = docs_dir.join("B.pdf");
    create_sample_pdf(&pdf_a, &["A-1", "A-2"]).unwrap();
    create_sample_pdf(&pdf_b, &["B-1"]).unwrap();

    let db_path = tmp.path().join("catalog.sqlite");
    let mut catalog = Catalog::open(&db_path).unwrap();
    catalog
        .add_location(&docs_dir, &DiscoveryOptions::default())
        .unwrap();

    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(ControlledScanner::new(), temp_store.clone());
    let engine = DefaultPdfEngine;

    let mut session = MergeSession::new(vec![pdf_b.clone(), pdf_a.clone()]);
    let mut prepared = session
        .check_and_prepare(Some(&mut catalog), &checker, &engine, &temp_store, &[])
        .unwrap();

    // Cancel Save As -> no output created, prepared result still exists.
    prepared.cancel_save_as();
    assert!(prepared.prepared_pdf.exists());
    assert_eq!(catalog.list_documents().unwrap().len(), 2);

    // Reject saving over an input file.
    let overwrite_err = prepared.save_as(&pdf_a).unwrap_err();
    assert!(matches!(
        overwrite_err,
        WorkflowError::Core(tss_core::CoreError::OverwriteInputRejected(_))
    ));

    // Write failure (nonexistent parent directory) preserves prepared result.
    let bad_dest = tmp.path().join("does-not-exist").join("out.pdf");
    assert!(prepared.save_as(&bad_dest).is_err());
    assert!(prepared.prepared_pdf.exists());
    assert!(!bad_dest.exists());

    // Later save to a valid destination succeeds and appears after refresh.
    let good_dest = docs_dir.join("merged.pdf");
    prepared.save_as(&good_dest).unwrap();
    assert!(good_dest.exists());

    catalog
        .refresh_location(&docs_dir, &DiscoveryOptions::default())
        .unwrap();
    let docs = catalog.list_documents().unwrap();
    assert_eq!(docs.len(), 3);
    let good_dest_canon = fs::canonicalize(&good_dest).unwrap();
    assert!(docs.iter().any(|d| d.path == good_dest_canon));
}
