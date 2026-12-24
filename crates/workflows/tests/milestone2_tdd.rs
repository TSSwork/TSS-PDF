use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;
use tss_catalog::{Catalog, DiscoveryOptions};
use tss_checks::{DocumentChecker, MalwareScanner, ScanVerdict};
use tss_core::{CheckConfigIdentity, DocumentFormat, TempJobStore};
use tss_engines::ocr::{OcrEngine, OcrLanguagePackManager, OcrPageResult};
use tss_engines::office::{
    ExcelToPdfOptions, LibreOfficeAdapter, OfficeConversionResult, OfficeToPdfEngine,
};
use tss_engines::{DefaultPdfEngine, EngineError, PdfEngine, create_sample_pdf};
use tss_workflows::WorkflowError;
use tss_workflows::excel::ExcelToPdfSession;
use tss_workflows::ocr::{OcrSession, PageOcrState};
use tss_workflows::reader::{FindResult, PrintScope, ReaderSession};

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

struct StubOcrEngine {
    fail_page: Option<usize>,
}

impl OcrEngine for StubOcrEngine {
    fn recognize_page(
        &self,
        _pdf_path: &Path,
        page_number: usize,
        languages: &[String],
        _tessdata_dir: &Path,
    ) -> Result<OcrPageResult, EngineError> {
        if self.fail_page == Some(page_number) {
            return Err(EngineError::Pdf(format!(
                "OCR failed on page {page_number}"
            )));
        }
        Ok(OcrPageResult {
            page_number,
            text: format!(
                "Circular Clause 42 Page {page_number} ({})",
                languages.join("+")
            ),
            languages_used: languages.to_vec(),
        })
    }
}

#[test]
fn reader_find_copy_print_and_image_only_ocr_handoff() {
    let tmp = TempDir::new().unwrap();
    let pdf_searchable = tmp.path().join("circular.pdf");
    create_sample_pdf(
        &pdf_searchable,
        &[
            "Office Circular 2026",
            "Clause 7: Leave Policy",
            "End of Circular",
        ],
    )
    .unwrap();

    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(CleanScanner, temp_store.clone());
    let engine = DefaultPdfEngine;

    let mut reader = ReaderSession::open(
        None,
        &checker,
        &engine,
        None,
        &temp_store,
        &pdf_searchable,
        false,
        None,
    )
    .unwrap();
    assert_eq!(reader.page_count, 3);
    assert!(reader.has_searchable_text());

    // Find & copy text
    let found = reader.find("Leave Policy");
    match found {
        FindResult::Matches(m) => {
            assert_eq!(m.len(), 1);
            assert_eq!(m[0].page, 2);
        }
        other => panic!("expected Matches, got {other:?}"),
    }
    assert_eq!(reader.find("nonexistent phrase"), FindResult::NoMatches);
    assert!(reader.copy_page_text(2).unwrap().contains("Clause 7"));

    // Print scopes: current page, page range, all pages
    reader.go_to_page(2);
    assert_eq!(
        reader.plan_print(PrintScope::CurrentPage).unwrap().pages,
        vec![2]
    );
    assert_eq!(
        reader
            .plan_print(PrintScope::PageRange { start: 1, end: 2 })
            .unwrap()
            .pages,
        vec![1, 2]
    );
    assert_eq!(
        reader.plan_print(PrintScope::AllPages).unwrap().pages,
        vec![1, 2, 3]
    );
    assert!(
        reader
            .plan_print(PrintScope::PageRange { start: 2, end: 5 })
            .is_err()
    );
    reader.close();

    // Image-only PDF (empty text layer) -> Reader Find suggests OCR!
    let scanned_pdf = tmp.path().join("scanned-circular.pdf");
    create_sample_pdf(&scanned_pdf, &["", ""]).unwrap();
    let orig_bytes = fs::read(&scanned_pdf).unwrap();

    let scanned_reader = ReaderSession::open(
        None,
        &checker,
        &engine,
        None,
        &temp_store,
        &scanned_pdf,
        false,
        None,
    )
    .unwrap();
    assert_eq!(
        scanned_reader.find("Clause 42"),
        FindResult::ImageOnlySuggestOcr
    );
    scanned_reader.close();

    // Run side-by-side OCR flow: missing pack blocks until imported offline.
    let pack_mgr = OcrLanguagePackManager::new(tmp.path().join("tessdata")).unwrap();
    let mut ocr = OcrSession::open(
        None,
        &checker,
        &engine,
        &scanned_pdf,
        vec!["sin".to_string(), "eng".to_string()],
        None,
        None,
    )
    .unwrap();
    assert!(!ocr.already_searchable);

    let ocr_engine = StubOcrEngine { fail_page: None };
    let missing_err = ocr.run_ocr(&ocr_engine, &pack_mgr, None).unwrap_err();
    assert!(matches!(missing_err, WorkflowError::MissingOcrPacks(ref v) if v.len() == 2));

    // Import offline packs locally.
    let sin_pack = tmp.path().join("usb-sin.traineddata");
    let eng_pack = tmp.path().join("usb-eng.traineddata");
    fs::write(&sin_pack, b"TESSDATA-SINHALA-VALID-PAYLOAD").unwrap();
    fs::write(&eng_pack, b"TESSDATA-ENGLISH-VALID-PAYLOAD").unwrap();
    pack_mgr.import_pack("sin", &sin_pack).unwrap();
    pack_mgr.import_pack("eng", &eng_pack).unwrap();

    // Run 1 page then cancel -> page 1 recognized, page 2 still NotProcessed.
    let processed = ocr.run_ocr(&ocr_engine, &pack_mgr, Some(1)).unwrap();
    assert_eq!(processed, 1);
    assert!(matches!(
        ocr.page_states.get(&1),
        Some(PageOcrState::Recognized { .. })
    ));
    assert_eq!(ocr.page_states.get(&2), Some(&PageOcrState::NotProcessed));

    // Preparing without allow_partial fails because page 2 is still unprocessed.
    assert!(matches!(
        ocr.prepare_searchable_pdf(&engine, &temp_store, false),
        Err(WorkflowError::PartialOcrConfirmationRequired)
    ));

    // Resume remaining pages and save searchable copy.
    let resumed = ocr.run_ocr(&ocr_engine, &pack_mgr, None).unwrap();
    assert_eq!(resumed, 1);
    let prepared = ocr
        .prepare_searchable_pdf(&engine, &temp_store, false)
        .unwrap();
    let searchable_out = tmp.path().join("scanned-circular-searchable.pdf");
    prepared.save_as(&searchable_out).unwrap();
    prepared.discard();

    // Reopen saved searchable PDF in Reader and find & copy recognized phrase!
    let reopened = ReaderSession::open(
        None,
        &checker,
        &engine,
        None,
        &temp_store,
        &searchable_out,
        false,
        None,
    )
    .unwrap();
    assert!(matches!(
        reopened.find("Circular Clause 42 Page 2"),
        FindResult::Matches(ref m) if m.len() == 1 && m[0].page == 2
    ));
    reopened.close();

    // Original scanned PDF bytes are unchanged.
    assert_eq!(fs::read(&scanned_pdf).unwrap(), orig_bytes);
}

#[test]
fn ocr_partial_failure_and_already_searchable_handling() {
    let tmp = TempDir::new().unwrap();
    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(CleanScanner, temp_store.clone());
    let engine = DefaultPdfEngine;

    // Already searchable PDF
    let searchable = tmp.path().join("already.pdf");
    create_sample_pdf(&searchable, &["Existing text here"]).unwrap();
    let ocr_already = OcrSession::open(
        None,
        &checker,
        &engine,
        &searchable,
        vec!["eng".to_string()],
        None,
        None,
    )
    .unwrap();
    assert!(ocr_already.already_searchable);

    // Partial failure on page 2 -> explicit allow_partial required
    let scanned = tmp.path().join("two-pages.pdf");
    create_sample_pdf(&scanned, &["", ""]).unwrap();
    let pack_mgr = OcrLanguagePackManager::new(tmp.path().join("tessdata")).unwrap();
    let eng_pack = tmp.path().join("eng.traineddata");
    fs::write(&eng_pack, b"TESSDATA-ENGLISH-VALID-PAYLOAD").unwrap();
    pack_mgr.import_pack("eng", &eng_pack).unwrap();

    let mut ocr = OcrSession::open(
        None,
        &checker,
        &engine,
        &scanned,
        vec!["eng".to_string()],
        None,
        None,
    )
    .unwrap();
    ocr.run_ocr(&StubOcrEngine { fail_page: Some(2) }, &pack_mgr, None)
        .unwrap();
    assert!(matches!(
        ocr.page_states.get(&2),
        Some(PageOcrState::RecognitionFailed(_))
    ));
    assert!(matches!(
        ocr.prepare_searchable_pdf(&engine, &temp_store, false),
        Err(WorkflowError::PartialOcrConfirmationRequired)
    ));
    let partial = ocr
        .prepare_searchable_pdf(&engine, &temp_store, true)
        .unwrap();
    assert!(partial.is_partial);
    assert_eq!(partial.pages_with_new_text, vec![1]);
    partial.discard();
}

struct StubOfficeEngine;

impl OfficeToPdfEngine for StubOfficeEngine {
    fn convert_to_pdf(
        &self,
        _input: &Path,
        output_pdf: &Path,
        _fit_to_page_width: bool,
    ) -> Result<OfficeConversionResult, EngineError> {
        create_sample_pdf(
            output_pdf,
            &["Register Row 1 LastCol=999\nFinalRow=TOTAL-500"],
        )?;
        Ok(OfficeConversionResult {
            output_pdf: output_pdf.to_path_buf(),
            warnings: Vec::new(),
        })
    }
}

#[test]
fn legacy_xls_conversion_through_checks_preview_and_save() {
    let tmp = TempDir::new().unwrap();
    let xls_path = tmp.path().join("register.xls");

    // Generate a genuine OLE2 .xls using LibreOffice if available, else a minimal OLE2 header fixture.
    let lo = LibreOfficeAdapter::system_default();
    let using_real_lo = if lo.is_available() {
        let csv = tmp.path().join("register.csv");
        fs::write(
            &csv,
            "ID,Item,LastCol\n00042,Circular,999\nTOTAL,FinalRow,500\n",
        )
        .unwrap();
        let profile = tmp.path().join("lo-gen-profile");
        let status = Command::new("libreoffice")
            .arg(format!(
                "-env:UserInstallation=file://{}",
                profile.display()
            ))
            .args(["--headless", "--convert-to", "xls", "--outdir"])
            .arg(tmp.path())
            .arg(&csv)
            .output();
        status.is_ok_and(|o| o.status.success()) && xls_path.exists()
    } else {
        false
    };

    if !using_real_lo {
        // Minimal OLE2 signature so content-type detection recognizes legacy .xls
        fs::write(
            &xls_path,
            [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0],
        )
        .unwrap();
    }

    let orig_xls = fs::read(&xls_path).unwrap();
    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(CleanScanner, temp_store.clone());
    let pdf_engine = DefaultPdfEngine;

    let session = ExcelToPdfSession::open(
        None,
        &checker,
        &xls_path,
        ExcelToPdfOptions {
            fit_to_page_width: true,
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let prepared = if using_real_lo {
        session
            .prepare_preview(&lo, &pdf_engine, &temp_store)
            .unwrap()
    } else {
        session
            .prepare_preview(&StubOfficeEngine, &pdf_engine, &temp_store)
            .unwrap()
    };

    assert!(prepared.page_count >= 1);
    let saved_pdf = tmp.path().join("register-out.pdf");
    prepared.save_as(&saved_pdf).unwrap();
    prepared.discard();

    let info = pdf_engine.validate_pdf(&saved_pdf).unwrap();
    assert!(info.page_count >= 1);
    // Source .xls is byte-for-byte unchanged.
    assert_eq!(fs::read(&xls_path).unwrap(), orig_xls);
}

#[test]
fn catalog_pins_overlap_and_tags_preserved_without_duplicates() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("drive");
    let reports = root.join("Reports");
    fs::create_dir_all(&reports).unwrap();
    let doc = reports.join("memo.pdf");
    create_sample_pdf(&doc, &["Memo"]).unwrap();

    let mut catalog = Catalog::open(&tmp.path().join("catalog.sqlite")).unwrap();
    let opts = DiscoveryOptions::default();

    // Add narrower folder first, assign tag, then add parent drive -> Reports becomes pin, no duplicates!
    let (s1, r1) = catalog.add_location(&reports, &opts).unwrap();
    assert!(!s1.is_pin);
    assert_eq!(r1.discovered, 1);
    catalog.assign_tag(&doc, "For review").unwrap();

    let (s2, _r2) = catalog.add_location(&root, &opts).unwrap();
    assert!(!s2.is_pin);
    let sources = catalog.list_sources().unwrap();
    assert_eq!(sources.len(), 2);
    let reports_canon = fs::canonicalize(&reports).unwrap();
    assert!(
        sources
            .iter()
            .any(|s| s.root_path == reports_canon && s.is_pin)
    );

    let docs = catalog.list_documents().unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].tags, vec!["For review"]);
    assert_eq!(docs[0].format, DocumentFormat::Pdf);
}
