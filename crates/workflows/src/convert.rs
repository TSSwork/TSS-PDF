use crate::WorkflowError;
use crate::organize::{PreparedSingleOutput, enforce_signed_and_protected, gate_single_input};
use std::path::Path;
use tss_catalog::Catalog;
use tss_checks::{DocumentChecker, MalwareScanner, OneTimeConfirmation};
use tss_core::protection::{ProtectedCopyChoice, SignedInputConfirmation};
use tss_core::{ActionKind, TempJobStore};
use tss_engines::PdfEngine;
use tss_engines::conversions::{PdfAProfile, PdfAValidationResult, PdfAValidator};

#[derive(Debug)]
pub enum PdfAOutcome {
    AlreadyConforms {
        profile: PdfAProfile,
        output: PreparedSingleOutput,
    },
    ValidationPassed {
        profile: PdfAProfile,
        output: PreparedSingleOutput,
    },
    ValidationFailed {
        profile: PdfAProfile,
        failed_rules: Vec<String>,
    },
    ValidatorUnavailable {
        reason: String,
    },
}

/// PDF to validated PDF/A workflow.
/// Save is ONLY available when the chosen profile passes independent `PdfAValidator` verification.
/// Never silently falls back to another profile or enables Save when validator is unavailable.
#[allow(clippy::too_many_arguments)]
pub fn run_pdf_to_pdfa<S: MalwareScanner, E: PdfEngine, V: PdfAValidator>(
    catalog: Option<&mut Catalog>,
    checker: &DocumentChecker<S>,
    pdf_engine: &E,
    validator: &V,
    temp_store: &TempJobStore,
    source_path: &Path,
    profile: PdfAProfile,
    confirmation: Option<&OneTimeConfirmation>,
    signed_confirmation: Option<&SignedInputConfirmation>,
    password_protected_input: bool,
    protected_choice: Option<&ProtectedCopyChoice>,
) -> Result<PdfAOutcome, WorkflowError> {
    let input = gate_single_input(
        catalog,
        checker,
        source_path,
        ActionKind::ConvertFromPdf("PDF/A".to_string()),
        confirmation,
    )?;

    // PDF/A excludes encryption: password-protected inputs require explicit unprotected-copy confirmation.
    enforce_signed_and_protected(
        std::slice::from_ref(&input.original_path),
        std::slice::from_ref(&input.snapshot_path),
        "Convert to PDF/A",
        signed_confirmation,
        password_protected_input,
        false,
        protected_choice,
    )?;

    let info = pdf_engine.validate_pdf(&input.snapshot_path)?;

    // Stage 1: Check whether source already conforms to the target profile.
    match validator.validate(&input.snapshot_path, &profile) {
        PdfAValidationResult::Passed { profile: p } => {
            let temp_dir = temp_store.create_job_dir("pdfa-already")?;
            let copy = temp_dir.file_path("archival.pdf");
            std::fs::copy(&input.snapshot_path, &copy).map_err(tss_core::CoreError::from)?;
            return Ok(PdfAOutcome::AlreadyConforms {
                profile: p,
                output: PreparedSingleOutput {
                    temp_dir,
                    prepared_pdf: copy,
                    source_paths: vec![input.original_path],
                    page_count: info.page_count,
                },
            });
        }
        PdfAValidationResult::ValidatorUnavailable(reason) => {
            return Ok(PdfAOutcome::ValidatorUnavailable { reason });
        }
        PdfAValidationResult::Failed { .. } => {}
    }

    // Stage 2: Generate PDF/A candidate (structural rewrite) and run independent validation.
    let temp_dir = temp_store.create_job_dir("pdfa")?;
    let candidate = temp_dir.file_path("archival-candidate.pdf");
    tss_engines::compress_pdf_lossless(&input.snapshot_path, &candidate)?;

    match validator.validate(&candidate, &profile) {
        PdfAValidationResult::Passed { profile: p } => Ok(PdfAOutcome::ValidationPassed {
            profile: p,
            output: PreparedSingleOutput {
                temp_dir,
                prepared_pdf: candidate,
                source_paths: vec![input.original_path],
                page_count: info.page_count,
            },
        }),
        PdfAValidationResult::Failed {
            profile: p,
            failed_rules,
        } => {
            temp_dir.cleanup();
            Ok(PdfAOutcome::ValidationFailed {
                profile: p,
                failed_rules,
            })
        }
        PdfAValidationResult::ValidatorUnavailable(reason) => {
            temp_dir.cleanup();
            Ok(PdfAOutcome::ValidatorUnavailable { reason })
        }
    }
}
