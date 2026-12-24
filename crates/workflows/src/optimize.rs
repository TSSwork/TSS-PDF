use crate::WorkflowError;
use crate::organize::{PreparedSingleOutput, enforce_signed_and_protected, gate_single_input};
use std::path::Path;
use tss_catalog::Catalog;
use tss_checks::{DocumentChecker, MalwareScanner, OneTimeConfirmation};
use tss_core::protection::SignedInputConfirmation;
use tss_core::{ActionKind, TempJobStore};
use tss_engines::{PdfEngine, attempt_repair_pdf, compress_pdf_lossless};

#[derive(Debug)]
pub enum CompressOutcome {
    SmallerCopyReady {
        output: PreparedSingleOutput,
        original_bytes: u64,
        compressed_bytes: u64,
    },
    NoReductionAchieved {
        original_bytes: u64,
        candidate_bytes: u64,
    },
}

pub fn run_compress_pdf<S: MalwareScanner, E: PdfEngine>(
    catalog: Option<&mut Catalog>,
    checker: &DocumentChecker<S>,
    pdf_engine: &E,
    temp_store: &TempJobStore,
    source_path: &Path,
    confirmation: Option<&OneTimeConfirmation>,
    signed_confirmation: Option<&SignedInputConfirmation>,
) -> Result<CompressOutcome, WorkflowError> {
    let input = gate_single_input(
        catalog,
        checker,
        source_path,
        ActionKind::CompressPdf,
        confirmation,
    )?;
    enforce_signed_and_protected(
        std::slice::from_ref(&input.original_path),
        std::slice::from_ref(&input.snapshot_path),
        "Compress PDF",
        signed_confirmation,
        false,
        true,
        None,
    )?;

    let temp_dir = temp_store.create_job_dir("compress")?;
    let out_pdf = temp_dir.file_path("compressed.pdf");
    let (orig_bytes, new_bytes) = compress_pdf_lossless(&input.snapshot_path, &out_pdf)?;
    let info = pdf_engine.validate_pdf(&out_pdf)?;

    if new_bytes < orig_bytes {
        Ok(CompressOutcome::SmallerCopyReady {
            output: PreparedSingleOutput {
                temp_dir,
                prepared_pdf: out_pdf,
                source_paths: vec![input.original_path],
                page_count: info.page_count,
            },
            original_bytes: orig_bytes,
            compressed_bytes: new_bytes,
        })
    } else {
        temp_dir.cleanup();
        Ok(CompressOutcome::NoReductionAchieved {
            original_bytes: orig_bytes,
            candidate_bytes: new_bytes,
        })
    }
}

#[derive(Debug)]
pub enum RepairOutcome {
    NoRepairNeeded {
        page_count: usize,
    },
    RecoveredCopyReady {
        output: PreparedSingleOutput,
    },
    RecoveredWithWarnings {
        output: PreparedSingleOutput,
        warnings: Vec<String>,
    },
    CouldNotRecover {
        reason: String,
    },
}

pub fn run_repair_pdf<S: MalwareScanner, E: PdfEngine>(
    catalog: Option<&mut Catalog>,
    checker: &DocumentChecker<S>,
    pdf_engine: &E,
    temp_store: &TempJobStore,
    source_path: &Path,
    confirmation: Option<&OneTimeConfirmation>,
) -> Result<RepairOutcome, WorkflowError> {
    let input = gate_single_input(
        catalog,
        checker,
        source_path,
        ActionKind::RepairPdf,
        confirmation,
    )?;

    // Check if the document already validates cleanly.
    if let Ok(info) = pdf_engine.validate_pdf(&input.snapshot_path)
        && info.page_count > 0
    {
        return Ok(RepairOutcome::NoRepairNeeded {
            page_count: info.page_count,
        });
    }

    let temp_dir = temp_store.create_job_dir("repair")?;
    let candidate = temp_dir.file_path("repaired.pdf");
    match attempt_repair_pdf(&input.snapshot_path, &candidate) {
        Err(e) => {
            temp_dir.cleanup();
            Ok(RepairOutcome::CouldNotRecover {
                reason: e.to_string(),
            })
        }
        Ok(warnings) => {
            // Fresh independent validation pass on the recovered candidate.
            match pdf_engine.validate_pdf(&candidate) {
                Ok(info) if info.page_count > 0 => {
                    let output = PreparedSingleOutput {
                        temp_dir,
                        prepared_pdf: candidate,
                        source_paths: vec![input.original_path],
                        page_count: info.page_count,
                    };
                    if warnings.is_empty() {
                        Ok(RepairOutcome::RecoveredCopyReady { output })
                    } else {
                        Ok(RepairOutcome::RecoveredWithWarnings { output, warnings })
                    }
                }
                Ok(_) => {
                    temp_dir.cleanup();
                    Ok(RepairOutcome::CouldNotRecover {
                        reason: "recovered candidate contained zero readable pages".to_string(),
                    })
                }
                Err(e) => {
                    temp_dir.cleanup();
                    Ok(RepairOutcome::CouldNotRecover {
                        reason: format!("recovered copy failed validation: {e}"),
                    })
                }
            }
        }
    }
}
