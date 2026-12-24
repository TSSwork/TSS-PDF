use std::env;
use std::path::{Path, PathBuf};
use tss_catalog::Catalog;
use tss_checks::{ClamScanAdapter, DocumentChecker};
use tss_core::TempJobStore;
use tss_engines::{DefaultPdfEngine, PdfEngine, QpdfEngine};
use tss_ui::AppController;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() >= 4 && args[1] == "checked-merge" {
        let folder = PathBuf::from(&args[2]);
        let output = PathBuf::from(&args[3]);
        if let Err(e) = run_checked_merge_demo(&folder, &output) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }

    println!("TSS PDF v1.0 (offline desktop workspace)");
    println!("Usage: tss-pdf checked-merge <folder> <output.pdf>");
}

fn run_checked_merge_demo(folder: &Path, output: &Path) -> Result<(), String> {
    let tmp = tempfile::TempDir::new().map_err(|e| e.to_string())?;
    let mut catalog =
        Catalog::open(&tmp.path().join("catalog.sqlite")).map_err(|e| e.to_string())?;
    let temp_store = TempJobStore::new(tmp.path().join("jobs")).map_err(|e| e.to_string())?;
    let scanner = ClamScanAdapter::system_default();
    let checker = DocumentChecker::new(scanner, temp_store.clone());

    let mut ui = AppController::new();
    ui.add_location(&mut catalog, folder)?;
    let pdfs: Vec<PathBuf> = ui.documents.iter().map(|d| d.path.clone()).collect();
    if pdfs.len() < 2 {
        return Err(format!(
            "expected at least 2 PDFs in {}, found {}",
            folder.display(),
            pdfs.len()
        ));
    }
    ui.toggle_check(&pdfs[0]);
    ui.toggle_check(&pdfs[1]);
    ui.open_merge_from_checked()?;
    ui.reorder_merge_move_earlier(1);

    let qpdf = QpdfEngine::system_default();
    if qpdf.is_available() {
        ui.run_merge(&mut catalog, &checker, &qpdf, &temp_store, &[])
            .map_err(|e| e.to_string())?;
    } else {
        let engine = DefaultPdfEngine;
        ui.run_merge(&mut catalog, &checker, &engine, &temp_store, &[])
            .map_err(|e| e.to_string())?;
    }

    ui.save_prepared_merge(output).map_err(|e| e.to_string())?;
    ui.back_to_library();
    ui.refresh_location(&mut catalog, folder)?;

    let info = DefaultPdfEngine
        .validate_pdf(output)
        .map_err(|e| e.to_string())?;
    println!(
        "Merged {} pages into {} (Library now has {} documents)",
        info.page_count,
        output.display(),
        ui.documents.len()
    );
    Ok(())
}
