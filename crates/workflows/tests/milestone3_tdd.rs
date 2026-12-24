use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use tempfile::TempDir;
use tss_checks::{
    DocumentChecker, MalwareScanner, OneTimeConfirmation, OpeningDecision, ScanVerdict,
};
use tss_core::protection::{ProtectedCopyChoice, SignedInputConfirmation};
use tss_core::{ActionKind, CheckConfigIdentity, IncompleteReason, TempJobStore};
use tss_engines::conversions::{
    JpgToPdfMode, PdfAProfile, PdfAValidationResult, PdfAValidator, PdfToJpgMode, PptxExportMode,
    convert_jpgs_to_pdf, convert_local_html_to_pdf, convert_pdf_to_docx, convert_pdf_to_jpgs,
    convert_pdf_to_pptx, write_tables_to_xlsx,
};
use tss_engines::{DefaultPdfEngine, PageRef, PdfEngine, create_sample_pdf};
use tss_i18n::Language;
use tss_workflows::WorkflowError;
use tss_workflows::convert::{PdfAOutcome, run_pdf_to_pdfa};
use tss_workflows::optimize::{CompressOutcome, RepairOutcome, run_compress_pdf, run_repair_pdf};
use tss_workflows::organize::{
    run_extract_pages, run_remove_pages, run_reorder_pages, run_split_pdf,
};
use tss_workflows::phone::{PhoneReceiveSession, PhoneSessionState};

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

struct IncompleteScanner;

impl MalwareScanner for IncompleteScanner {
    fn config_identity(&self) -> CheckConfigIdentity {
        CleanScanner.config_identity()
    }

    fn scan_file(&self, _path: &Path) -> ScanVerdict {
        ScanVerdict::Incomplete {
            reason: IncompleteReason::Timeout,
            detail: "timeout".to_string(),
        }
    }
}

#[test]
fn organize_split_remove_extract_and_reorder_cross_document() {
    let tmp = TempDir::new().unwrap();
    let ten_page = tmp.path().join("ten.pdf");
    let labels: Vec<String> = (1..=10).map(|i| format!("PAGE-{i:02}")).collect();
    let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    create_sample_pdf(&ten_page, &label_refs).unwrap();

    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(CleanScanner, temp_store.clone());
    let engine = DefaultPdfEngine;

    // 1. Split 10-page PDF after 3 and 7 -> Part 1 (1..=3), Part 2 (4..=7), Part 3 (8..=10).
    let mut split = run_split_pdf(
        None,
        &checker,
        &engine,
        &temp_store,
        &ten_page,
        &[3, 7],
        None,
        None,
        false,
        None,
    )
    .unwrap();
    assert_eq!(split.parts.len(), 3);
    assert_eq!((split.parts[0].start_page, split.parts[0].end_page), (1, 3));
    assert_eq!((split.parts[1].start_page, split.parts[1].end_page), (4, 7));
    assert_eq!(
        (split.parts[2].start_page, split.parts[2].end_page),
        (8, 10)
    );

    // Save Part 1, fail saving remaining into a nonexistent folder, then retry into a valid folder.
    let out_dir = tmp.path().join("split-out");
    fs::create_dir_all(&out_dir).unwrap();
    split.save_part(0, &out_dir.join("p1.pdf")).unwrap();
    assert_eq!(split.unsaved_count(), 2);

    let (saved_bad, failed_bad) = split.save_remaining(&tmp.path().join("missing-dir"), "ten");
    assert_eq!(saved_bad, 0);
    assert_eq!(failed_bad, 2);
    assert_eq!(split.unsaved_count(), 2);

    let (saved_ok, failed_ok) = split.save_remaining(&out_dir, "ten");
    assert_eq!(saved_ok, 2);
    assert_eq!(failed_ok, 0);
    assert_eq!(split.unsaved_count(), 0);
    split.discard();

    // 2. Remove pages 2 and 5 vs Extract pages [5, 2] -> opposite sets in source order!
    let removed = run_remove_pages(
        None,
        &checker,
        &engine,
        &temp_store,
        &ten_page,
        &[2, 5],
        None,
        None,
    )
    .unwrap();
    assert_eq!(removed.page_count, 8);
    let rem_info = engine.validate_pdf(&removed.prepared_pdf).unwrap();
    assert!(
        rem_info
            .page_texts
            .iter()
            .all(|t| !t.contains("PAGE-02") && !t.contains("PAGE-05"))
    );
    removed.discard();

    // Removing every page is disabled.
    assert!(
        run_remove_pages(
            None,
            &checker,
            &engine,
            &temp_store,
            &ten_page,
            &(1..=10).collect::<Vec<_>>(),
            None,
            None,
        )
        .is_err()
    );

    // Extracting [5, 2] outputs [2, 5] in source order.
    let extracted = run_extract_pages(
        None,
        &checker,
        &engine,
        &temp_store,
        &ten_page,
        &[5, 2],
        None,
        None,
        false,
        None,
    )
    .unwrap();
    assert_eq!(extracted.page_count, 2);
    let ext_info = engine.validate_pdf(&extracted.prepared_pdf).unwrap();
    assert!(ext_info.page_texts[0].contains("PAGE-02"));
    assert!(ext_info.page_texts[1].contains("PAGE-05"));
    extracted.discard();

    // Extracting all pages is allowed.
    let ext_all = run_extract_pages(
        None,
        &checker,
        &engine,
        &temp_store,
        &ten_page,
        &(1..=10).collect::<Vec<_>>(),
        None,
        None,
        false,
        None,
    )
    .unwrap();
    assert_eq!(ext_all.page_count, 10);
    ext_all.discard();

    // 3. Reorder pages across two documents.
    let doc_b = tmp.path().join("b.pdf");
    create_sample_pdf(&doc_b, &["B-ONLY"]).unwrap();
    let reordered = run_reorder_pages(
        None,
        &checker,
        &engine,
        &temp_store,
        &[ten_page.clone(), doc_b.clone()],
        &[
            PageRef {
                source_index: 1,
                page_number: 1,
            },
            PageRef {
                source_index: 0,
                page_number: 10,
            },
            PageRef {
                source_index: 0,
                page_number: 1,
            },
        ],
        &[],
        None,
    )
    .unwrap();
    let re_info = engine.validate_pdf(&reordered.prepared_pdf).unwrap();
    assert_eq!(re_info.page_count, 3);
    assert!(re_info.page_texts[0].contains("B-ONLY"));
    assert!(re_info.page_texts[1].contains("PAGE-10"));
    assert!(re_info.page_texts[2].contains("PAGE-01"));
    reordered.discard();
}

#[test]
fn optimize_compress_and_repair_outcomes() {
    let tmp = TempDir::new().unwrap();
    let pdf = tmp.path().join("doc.pdf");
    create_sample_pdf(&pdf, &["Compressible text"]).unwrap();

    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(CleanScanner, temp_store.clone());
    let engine = DefaultPdfEngine;

    // Compress returns either SmallerCopyReady or NoReductionAchieved (never claims reduction if equal/larger).
    let outcome = run_compress_pdf(None, &checker, &engine, &temp_store, &pdf, None, None).unwrap();
    match outcome {
        CompressOutcome::SmallerCopyReady {
            original_bytes,
            compressed_bytes,
            output,
        } => {
            assert!(compressed_bytes < original_bytes);
            output.discard();
        }
        CompressOutcome::NoReductionAchieved {
            original_bytes,
            candidate_bytes,
        } => {
            assert!(candidate_bytes >= original_bytes);
        }
    }

    // Valid PDF -> NoRepairNeeded.
    let rep_ok = run_repair_pdf(None, &checker, &engine, &temp_store, &pdf, None).unwrap();
    assert!(matches!(
        rep_ok,
        RepairOutcome::NoRepairNeeded { page_count: 1 }
    ));

    // Truncated damaged PDF candidate -> accepted by Repair intake, returns CouldNotRecover (no save offered).
    let truncated = tmp.path().join("truncated.pdf");
    fs::write(
        &truncated,
        b"%PDF-1.5\n1 0 obj\n<< /Type /Page >>\nendobj\n",
    )
    .unwrap();
    let rep_bad = run_repair_pdf(None, &checker, &engine, &temp_store, &truncated, None).unwrap();
    assert!(matches!(rep_bad, RepairOutcome::CouldNotRecover { .. }));
}

struct StubPdfAValidator {
    result: PdfAValidationResult,
}

impl PdfAValidator for StubPdfAValidator {
    fn validate(&self, _pdf_path: &Path, _profile: &PdfAProfile) -> PdfAValidationResult {
        self.result.clone()
    }
}

#[test]
fn conversions_images_html_ooxml_and_validated_pdfa() {
    let tmp = TempDir::new().unwrap();
    let engine = DefaultPdfEngine;

    // 1. JPG -> PDF (combined and separate)
    let jpg1 = tmp.path().join("img1.jpg");
    let jpg2 = tmp.path().join("img2.jpg");
    image::RgbImage::from_pixel(100, 80, image::Rgb([200, 100, 50]))
        .save_with_format(&jpg1, image::ImageFormat::Jpeg)
        .unwrap();
    image::RgbImage::from_pixel(120, 90, image::Rgb([50, 100, 200]))
        .save_with_format(&jpg2, image::ImageFormat::Jpeg)
        .unwrap();

    let combined_pdf = tmp.path().join("combined.pdf");
    convert_jpgs_to_pdf(
        &[jpg2.clone(), jpg1.clone()],
        &combined_pdf,
        JpgToPdfMode::OneCombinedPdf,
    )
    .unwrap();
    assert_eq!(engine.validate_pdf(&combined_pdf).unwrap().page_count, 2);

    let sep_dir = tmp.path().join("sep-pdfs");
    let sep_outs =
        convert_jpgs_to_pdf(&[jpg1, jpg2], &sep_dir, JpgToPdfMode::SeparatePdfs).unwrap();
    assert_eq!(sep_outs.len(), 2);

    // 2. PDF -> JPG (separate numbered + combined vertical + too large guard)
    let five_page = tmp.path().join("report.pdf");
    create_sample_pdf(&five_page, &["P1", "P2", "P3", "P4", "P5"]).unwrap();
    let jpg_out_dir = tmp.path().join("jpgs");
    let sep_jpgs = convert_pdf_to_jpgs(
        &engine,
        &five_page,
        &[5, 2],
        &jpg_out_dir,
        "report",
        PdfToJpgMode::SeparateImages,
    )
    .unwrap();
    assert_eq!(sep_jpgs.len(), 2);
    assert!(sep_jpgs[0].ends_with("report-page-02.jpg"));
    assert!(sep_jpgs[1].ends_with("report-page-05.jpg"));

    let combined_jpg = convert_pdf_to_jpgs(
        &engine,
        &five_page,
        &[2, 5],
        &jpg_out_dir,
        "report",
        PdfToJpgMode::OneCombinedVerticalImage {
            max_combined_height_px: 10_000,
        },
    )
    .unwrap();
    assert_eq!(combined_jpg.len(), 1);

    let too_large = convert_pdf_to_jpgs(
        &engine,
        &five_page,
        &[2, 5],
        &jpg_out_dir,
        "report",
        PdfToJpgMode::OneCombinedVerticalImage {
            max_combined_height_px: 100,
        },
    );
    assert!(too_large.is_err());

    // 3. Local HTML -> PDF: blocks remote URLs, strips scripts, reports missing local assets
    let html_file = tmp.path().join("notice.html");
    let css_file = tmp.path().join("style.css");
    fs::write(&css_file, "body { color: black; }").unwrap();
    fs::write(
        &html_file,
        r#"<!doctype html><html><head>
        <link rel="stylesheet" href="style.css">
        <link rel="stylesheet" href="missing.css">
        <script>alert('xss')</script>
        </head><body><img src="https://example.com/tracker.png"><p>Official Notice</p></body></html>"#,
    )
    .unwrap();
    let html_pdf = tmp.path().join("notice.pdf");
    let report = convert_local_html_to_pdf(&html_file, &[css_file], &html_pdf).unwrap();
    assert_eq!(report.scripts_disabled_count, 1);
    assert_eq!(
        report.blocked_remote_urls,
        vec!["https://example.com/tracker.png"]
    );
    assert_eq!(report.missing_local_assets, vec!["missing.css"]);
    let html_info = engine.validate_pdf(&html_pdf).unwrap();
    assert!(html_info.page_texts[0].contains("Official Notice"));
    assert!(!html_info.page_texts[0].contains("alert"));

    // 4. PDF -> DOCX, XLSX (preserving leading zero "00042"), PPTX (editable vs image mode)
    let docx_out = tmp.path().join("report.docx");
    assert_eq!(
        convert_pdf_to_docx(&engine, &five_page, &docx_out).unwrap(),
        5
    );
    assert!(docx_out.exists());

    let xlsx_out = tmp.path().join("tables.xlsx");
    write_tables_to_xlsx(
        &[
            vec!["Code".to_string(), "Name".to_string()],
            vec!["00042".to_string(), "Circular".to_string()],
        ],
        &xlsx_out,
    )
    .unwrap();
    // Verify leading zero "00042" is preserved verbatim inside xl/worksheets/sheet1.xml!
    let xlsx_file = fs::File::open(&xlsx_out).unwrap();
    let mut archive = zip::ZipArchive::new(xlsx_file).unwrap();
    let mut sheet_xml = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut sheet_xml)
        .unwrap();
    assert!(sheet_xml.contains("<t>00042</t>"));

    // Image-only PDF fails EditableSlides PPTX, succeeds with explicit OneImagePerSlide.
    let blank_pdf = tmp.path().join("blank.pdf");
    create_sample_pdf(&blank_pdf, &[""]).unwrap();
    let pptx_out = tmp.path().join("slides.pptx");
    assert!(
        convert_pdf_to_pptx(
            &engine,
            &blank_pdf,
            &pptx_out,
            PptxExportMode::EditableSlides
        )
        .is_err()
    );
    assert_eq!(
        convert_pdf_to_pptx(
            &engine,
            &blank_pdf,
            &pptx_out,
            PptxExportMode::OneImagePerSlide
        )
        .unwrap(),
        1
    );

    // 5. PDF -> Validated PDF/A gates Save on independent validator
    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(CleanScanner, temp_store.clone());

    let pass_val = StubPdfAValidator {
        result: PdfAValidationResult::Passed {
            profile: PdfAProfile::PdfA2b,
        },
    };
    let res_pass = run_pdf_to_pdfa(
        None,
        &checker,
        &engine,
        &pass_val,
        &temp_store,
        &five_page,
        PdfAProfile::PdfA2b,
        None,
        None,
        false,
        None,
    )
    .unwrap();
    assert!(matches!(res_pass, PdfAOutcome::AlreadyConforms { .. }));

    let fail_val = StubPdfAValidator {
        result: PdfAValidationResult::Failed {
            profile: PdfAProfile::PdfA2b,
            failed_rules: vec!["6.2.11.4 Font not embedded".to_string()],
        },
    };
    let res_fail = run_pdf_to_pdfa(
        None,
        &checker,
        &engine,
        &fail_val,
        &temp_store,
        &five_page,
        PdfAProfile::PdfA2b,
        None,
        None,
        false,
        None,
    )
    .unwrap();
    assert!(matches!(res_fail, PdfAOutcome::ValidationFailed { .. }));

    let missing_val = StubPdfAValidator {
        result: PdfAValidationResult::ValidatorUnavailable("veraPDF missing".to_string()),
    };
    let res_unavail = run_pdf_to_pdfa(
        None,
        &checker,
        &engine,
        &missing_val,
        &temp_store,
        &five_page,
        PdfAProfile::PdfA2b,
        None,
        None,
        false,
        None,
    )
    .unwrap();
    assert!(matches!(
        res_unavail,
        PdfAOutcome::ValidatorUnavailable { .. }
    ));
}

#[test]
fn phone_receive_localized_upload_one_use_token_and_checks() {
    let tmp = TempDir::new().unwrap();
    let sample_pdf = tmp.path().join("from-phone.pdf");
    create_sample_pdf(&sample_pdf, &["Phone Circular"]).unwrap();
    let pdf_bytes = fs::read(&sample_pdf).unwrap();

    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let session = PhoneReceiveSession::start(
        "Office-PC".to_string(),
        Language::Sinhala,
        120,
        1024 * 1024,
        &temp_store,
    )
    .unwrap();
    let addr = session.bind_addr;
    let token = session.token.clone();

    // 1. GET localized Sinhala upload page
    let handle_get = std::thread::spawn(move || {
        let mut s = TcpStream::connect(addr).unwrap();
        write!(s, "GET /upload/{token} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        resp
    });
    assert_eq!(session.handle_one_connection().unwrap(), 200);
    let get_resp = handle_get.join().unwrap();
    assert!(get_resp.contains("PDF තෝරන්න"));

    // 2. POST valid PDF (with traversal filename in header — must stay inside private temp dir!)
    let token2 = session.token.clone();
    let bytes_clone = pdf_bytes.clone();
    let handle_post = std::thread::spawn(move || {
        let mut s = TcpStream::connect(addr).unwrap();
        write!(
            s,
            "POST /upload/{token2} HTTP/1.1\r\nHost: localhost\r\nX-Filename: ../../evil.pdf\r\nContent-Length: {}\r\n\r\n",
            bytes_clone.len()
        )
        .unwrap();
        s.write_all(&bytes_clone).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        resp
    });
    assert_eq!(session.handle_one_connection().unwrap(), 200);
    let post_resp = handle_post.join().unwrap();
    assert!(post_resp.contains("මෙම පරිගණකයට යවන ලදී"));
    assert!(matches!(
        session.state(),
        PhoneSessionState::ReceivedAndStaged { .. }
    ));

    // 3. Replay POST with same token is rejected immediately with 409 Conflict.
    let token3 = session.token.clone();
    let handle_replay = std::thread::spawn(move || {
        let mut s = TcpStream::connect(addr).unwrap();
        write!(
            s,
            "POST /upload/{token3} HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\n\r\ntest"
        )
        .unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        resp
    });
    assert_eq!(session.handle_one_connection().unwrap(), 409);
    assert!(handle_replay.join().unwrap().contains("409"));

    // 4. Incomplete check blocks Add to library, but allows one-time Open in Organize PDF.
    let inc_checker = DocumentChecker::new(IncompleteScanner, temp_store.clone());
    let dest = tmp.path().join("kept-from-phone.pdf");
    assert!(session.add_to_library(None, &inc_checker, &dest).is_err());
    assert!(!dest.exists());

    let decision_need = session
        .check_staged(None, &inc_checker, ActionKind::MergePdfs, None)
        .unwrap();
    let sha = match decision_need {
        OpeningDecision::NeedsConfirmation { input, .. } => input.identity.sha256,
        other => panic!("expected NeedsConfirmation, got {other:?}"),
    };
    let ok_conf = OneTimeConfirmation {
        file_sha256: sha,
        action: ActionKind::MergePdfs,
    };
    let decision_ok = session
        .check_staged(None, &inc_checker, ActionKind::MergePdfs, Some(&ok_conf))
        .unwrap();
    assert!(matches!(
        decision_ok,
        OpeningDecision::Permitted {
            opened_without_completed_check: true,
            ..
        }
    ));

    // 5. Clean check allows Add to library and preserves exact received bytes.
    let clean_checker = DocumentChecker::new(CleanScanner, temp_store.clone());
    session.add_to_library(None, &clean_checker, &dest).unwrap();
    assert_eq!(fs::read(&dest).unwrap(), pdf_bytes);
    session.cancel_and_cleanup();
}

#[test]
fn signed_input_password_copy_and_interrupted_restart_cleanup() {
    let tmp = TempDir::new().unwrap();
    let temp_store = TempJobStore::new(tmp.path().join("jobs")).unwrap();
    let checker = DocumentChecker::new(CleanScanner, temp_store.clone());
    let engine = DefaultPdfEngine;

    // 1. Digitally signed input requires explicit confirmation before derived output.
    let signed_pdf = tmp.path().join("signed-circular.pdf");
    create_sample_pdf(&signed_pdf, &["Signed Page 1", "Signed Page 2"]).unwrap();
    let mut bytes = fs::read(&signed_pdf).unwrap();
    bytes.extend_from_slice(b"\n% /Type /Sig /ByteRange [0 10 20 30]\n");
    fs::write(&signed_pdf, &bytes).unwrap();
    let orig_signed = bytes;

    let err = run_extract_pages(
        None,
        &checker,
        &engine,
        &temp_store,
        &signed_pdf,
        &[1],
        None,
        None,
        false,
        None,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        WorkflowError::SignedInputConfirmationRequired { .. }
    ));

    let conf = SignedInputConfirmation {
        confirmed_paths: vec![fs::canonicalize(&signed_pdf).unwrap()],
        action_label: "Extract pages".to_string(),
    };
    let out = run_extract_pages(
        None,
        &checker,
        &engine,
        &temp_store,
        &signed_pdf,
        &[1],
        None,
        Some(&conf),
        false,
        None,
    )
    .unwrap();
    let saved = tmp.path().join("signed-extracted.pdf");
    out.save_as(&saved).unwrap();
    out.discard();
    assert_eq!(fs::read(&signed_pdf).unwrap(), orig_signed);

    // 2. Password-protected input: default ProtectNewPdf or explicit SaveWithoutPassword.
    let protected_err = run_extract_pages(
        None,
        &checker,
        &engine,
        &temp_store,
        &signed_pdf,
        &[1],
        None,
        Some(&conf),
        true,
        None,
    )
    .unwrap_err();
    assert!(matches!(
        protected_err,
        WorkflowError::ProtectedCopyConfirmationRequired(_)
    ));

    let unconfirmed_unprotected = ProtectedCopyChoice::SaveWithoutPassword {
        explicit_confirmation: false,
    };
    assert!(
        run_extract_pages(
            None,
            &checker,
            &engine,
            &temp_store,
            &signed_pdf,
            &[1],
            None,
            Some(&conf),
            true,
            Some(&unconfirmed_unprotected),
        )
        .is_err()
    );

    let confirmed_protected = ProtectedCopyChoice::ProtectNewPdf {
        new_password: "new-secret-2026".to_string(),
        confirm_password: "new-secret-2026".to_string(),
    };
    let out_prot = run_extract_pages(
        None,
        &checker,
        &engine,
        &temp_store,
        &signed_pdf,
        &[1],
        None,
        Some(&conf),
        true,
        Some(&confirmed_protected),
    )
    .unwrap();
    out_prot.discard();

    // 3. Interrupted job restart cleanup: save 2 parts, simulate crash, restart cleans temp dirs safely.
    let five_pdf = tmp.path().join("five.pdf");
    create_sample_pdf(&five_pdf, &["1", "2", "3", "4", "5"]).unwrap();
    let orig_five = fs::read(&five_pdf).unwrap();

    let mut split = run_split_pdf(
        None,
        &checker,
        &engine,
        &temp_store,
        &five_pdf,
        &[1, 2, 3, 4],
        None,
        None,
        false,
        None,
    )
    .unwrap();
    let saved_1 = tmp.path().join("part-1.pdf");
    let saved_2 = tmp.path().join("part-2.pdf");
    split.save_part(0, &saved_1).unwrap();
    split.save_part(1, &saved_2).unwrap();
    // Simulate crash by dropping without calling discard() and leaving an abandoned OCR temp file.
    let abandoned_ocr = temp_store.create_job_dir("ocr-decrypted").unwrap();
    fs::write(abandoned_ocr.file_path("decrypted.pdf"), b"secret").unwrap();
    drop(split);

    let removed_first = temp_store.cleanup_abandoned_jobs().unwrap();
    assert!(removed_first >= 2);
    // Safe to repeat on a second relaunch:
    assert_eq!(temp_store.cleanup_abandoned_jobs().unwrap(), 0);
    // Completed saves and original remain intact:
    assert!(saved_1.exists());
    assert!(saved_2.exists());
    assert_eq!(fs::read(&five_pdf).unwrap(), orig_five);
}
