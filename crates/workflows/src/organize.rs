use crate::WorkflowError;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tss_catalog::Catalog;
use tss_checks::{DocumentChecker, MalwareScanner, OneTimeConfirmation, OpeningDecision};
use tss_core::protection::{
    ProtectedCopyChoice, SignedInputConfirmation, detect_digital_signature,
    validate_protected_copy_choice,
};
use tss_core::{ActionKind, JobTempDir, TempJobStore, atomic_commit_file};
use tss_engines::{PageRef, PdfEngine, assemble_page_plan};

#[derive(Debug, Clone)]
pub struct SplitPart {
    pub part_number: usize,
    pub start_page: usize,
    pub end_page: usize,
    pub prepared_pdf: PathBuf,
    pub saved_to: Option<PathBuf>,
    pub last_error: Option<String>,
}

#[derive(Debug)]
pub struct PreparedSplit {
    pub temp_dir: JobTempDir,
    pub source_path: PathBuf,
    pub parts: Vec<SplitPart>,
}

impl PreparedSplit {
    pub fn save_part(&mut self, part_index: usize, dest: &Path) -> Result<(), WorkflowError> {
        let part = self
            .parts
            .get_mut(part_index)
            .ok_or(WorkflowError::NoPreparedOutput)?;
        match atomic_commit_file(
            &part.prepared_pdf,
            dest,
            std::slice::from_ref(&self.source_path),
        ) {
            Ok(()) => {
                part.saved_to = Some(dest.to_path_buf());
                part.last_error = None;
                Ok(())
            }
            Err(e) => {
                part.last_error = Some(e.to_string());
                Err(WorkflowError::Core(e))
            }
        }
    }

    /// Saves all unsaved parts to `output_dir`, reporting per-part failures while preserving
    /// already-saved parts so the user can call `retry_unsaved`.
    pub fn save_remaining(&mut self, output_dir: &Path, stem: &str) -> (usize, usize) {
        let mut saved_now = 0usize;
        let mut failed_now = 0usize;
        for idx in 0..self.parts.len() {
            if self.parts[idx].saved_to.is_some() {
                continue;
            }
            let dest = output_dir.join(format!(
                "{stem}-part-{:02}.pdf",
                self.parts[idx].part_number
            ));
            if self.save_part(idx, &dest).is_ok() {
                saved_now += 1;
            } else {
                failed_now += 1;
            }
        }
        (saved_now, failed_now)
    }

    pub fn unsaved_count(&self) -> usize {
        self.parts.iter().filter(|p| p.saved_to.is_none()).count()
    }

    pub fn discard(self) {
        self.temp_dir.cleanup();
    }
}

/// Computes split ranges from 1-based boundary pages (e.g. 10 pages split after [3, 7] -> 1..=3, 4..=7, 8..=10).
pub fn compute_split_ranges(
    page_count: usize,
    split_after_pages: &[usize],
) -> Result<Vec<(usize, usize)>, WorkflowError> {
    if page_count < 2 {
        return Err(WorkflowError::InvalidOperation(
            "At least two pages are needed to split this file".to_string(),
        ));
    }
    let mut bounds: Vec<usize> = split_after_pages
        .iter()
        .copied()
        .filter(|&b| b >= 1 && b < page_count)
        .collect();
    bounds.sort_unstable();
    bounds.dedup();
    if bounds.is_empty() {
        return Err(WorkflowError::InvalidOperation(
            "Set at least one split boundary".to_string(),
        ));
    }

    let mut ranges = Vec::new();
    let mut start = 1usize;
    for b in bounds {
        ranges.push((start, b));
        start = b + 1;
    }
    ranges.push((start, page_count));
    Ok(ranges)
}

#[allow(clippy::too_many_arguments)]
pub fn run_split_pdf<S: MalwareScanner, E: PdfEngine>(
    catalog: Option<&mut Catalog>,
    checker: &DocumentChecker<S>,
    pdf_engine: &E,
    temp_store: &TempJobStore,
    source_path: &Path,
    split_after_pages: &[usize],
    confirmation: Option<&OneTimeConfirmation>,
    signed_confirmation: Option<&SignedInputConfirmation>,
    password_protected_input: bool,
    protected_choice: Option<&ProtectedCopyChoice>,
) -> Result<PreparedSplit, WorkflowError> {
    let input = gate_single_input(
        catalog,
        checker,
        source_path,
        ActionKind::SplitPdf,
        confirmation,
    )?;
    enforce_signed_and_protected(
        std::slice::from_ref(&input.original_path),
        std::slice::from_ref(&input.snapshot_path),
        "Split PDF",
        signed_confirmation,
        password_protected_input,
        true,
        protected_choice,
    )?;

    let info = pdf_engine.validate_pdf(&input.snapshot_path)?;
    let ranges = compute_split_ranges(info.page_count, split_after_pages)?;

    let temp_dir = temp_store.create_job_dir("split")?;
    let mut parts = Vec::with_capacity(ranges.len());
    for (idx, (start, end)) in ranges.into_iter().enumerate() {
        let plan: Vec<PageRef> = (start..=end)
            .map(|p| PageRef {
                source_index: 0,
                page_number: p,
            })
            .collect();
        let part_num = idx + 1;
        let out_pdf = temp_dir.file_path(&format!("part-{part_num:02}.pdf"));
        assemble_page_plan(std::slice::from_ref(&input.snapshot_path), &plan, &out_pdf)?;
        pdf_engine.validate_pdf(&out_pdf)?;
        parts.push(SplitPart {
            part_number: part_num,
            start_page: start,
            end_page: end,
            prepared_pdf: out_pdf,
            saved_to: None,
            last_error: None,
        });
    }

    Ok(PreparedSplit {
        temp_dir,
        source_path: input.original_path,
        parts,
    })
}

#[derive(Debug)]
pub struct PreparedSingleOutput {
    pub temp_dir: JobTempDir,
    pub prepared_pdf: PathBuf,
    pub source_paths: Vec<PathBuf>,
    pub page_count: usize,
}

impl PreparedSingleOutput {
    pub fn save_as(&self, dest: &Path) -> Result<(), WorkflowError> {
        atomic_commit_file(&self.prepared_pdf, dest, &self.source_paths)?;
        Ok(())
    }

    pub fn discard(self) {
        self.temp_dir.cleanup();
    }
}

/// Remove marked pages (keeping unmarked pages in source order).
/// Rejects removing 0 pages or removing all pages.
#[allow(clippy::too_many_arguments)]
pub fn run_remove_pages<S: MalwareScanner, E: PdfEngine>(
    catalog: Option<&mut Catalog>,
    checker: &DocumentChecker<S>,
    pdf_engine: &E,
    temp_store: &TempJobStore,
    source_path: &Path,
    pages_to_remove: &[usize],
    confirmation: Option<&OneTimeConfirmation>,
    signed_confirmation: Option<&SignedInputConfirmation>,
) -> Result<PreparedSingleOutput, WorkflowError> {
    let input = gate_single_input(
        catalog,
        checker,
        source_path,
        ActionKind::RemovePages,
        confirmation,
    )?;
    enforce_signed_and_protected(
        std::slice::from_ref(&input.original_path),
        std::slice::from_ref(&input.snapshot_path),
        "Remove pages",
        signed_confirmation,
        false,
        true,
        None,
    )?;

    let info = pdf_engine.validate_pdf(&input.snapshot_path)?;
    let remove_set: HashSet<usize> = pages_to_remove
        .iter()
        .copied()
        .filter(|&p| p >= 1 && p <= info.page_count)
        .collect();
    if remove_set.is_empty() {
        return Err(WorkflowError::InvalidOperation(
            "Mark at least one page to remove".to_string(),
        ));
    }
    let kept: Vec<PageRef> = (1..=info.page_count)
        .filter(|p| !remove_set.contains(p))
        .map(|p| PageRef {
            source_index: 0,
            page_number: p,
        })
        .collect();
    if kept.is_empty() {
        return Err(WorkflowError::InvalidOperation(
            "Cannot remove every page; at least one page must remain".to_string(),
        ));
    }

    let temp_dir = temp_store.create_job_dir("remove-pages")?;
    let out_pdf = temp_dir.file_path("removed.pdf");
    assemble_page_plan(std::slice::from_ref(&input.snapshot_path), &kept, &out_pdf)?;
    let out_info = pdf_engine.validate_pdf(&out_pdf)?;
    Ok(PreparedSingleOutput {
        temp_dir,
        prepared_pdf: out_pdf,
        source_paths: vec![input.original_path],
        page_count: out_info.page_count,
    })
}

/// Extract marked pages in source order (even if selected in another order).
/// Extracting every page is allowed; empty selection is rejected.
#[allow(clippy::too_many_arguments)]
pub fn run_extract_pages<S: MalwareScanner, E: PdfEngine>(
    catalog: Option<&mut Catalog>,
    checker: &DocumentChecker<S>,
    pdf_engine: &E,
    temp_store: &TempJobStore,
    source_path: &Path,
    pages_to_extract: &[usize],
    confirmation: Option<&OneTimeConfirmation>,
    signed_confirmation: Option<&SignedInputConfirmation>,
    password_protected_input: bool,
    protected_choice: Option<&ProtectedCopyChoice>,
) -> Result<PreparedSingleOutput, WorkflowError> {
    let input = gate_single_input(
        catalog,
        checker,
        source_path,
        ActionKind::ExtractPages,
        confirmation,
    )?;
    enforce_signed_and_protected(
        std::slice::from_ref(&input.original_path),
        std::slice::from_ref(&input.snapshot_path),
        "Extract pages",
        signed_confirmation,
        password_protected_input,
        true,
        protected_choice,
    )?;

    let info = pdf_engine.validate_pdf(&input.snapshot_path)?;
    let mut keep_pages: Vec<usize> = pages_to_extract
        .iter()
        .copied()
        .filter(|&p| p >= 1 && p <= info.page_count)
        .collect();
    keep_pages.sort_unstable();
    keep_pages.dedup();
    if keep_pages.is_empty() {
        return Err(WorkflowError::InvalidOperation(
            "Select at least one page to extract".to_string(),
        ));
    }

    let plan: Vec<PageRef> = keep_pages
        .into_iter()
        .map(|p| PageRef {
            source_index: 0,
            page_number: p,
        })
        .collect();
    let temp_dir = temp_store.create_job_dir("extract-pages")?;
    let out_pdf = temp_dir.file_path("extracted.pdf");
    assemble_page_plan(std::slice::from_ref(&input.snapshot_path), &plan, &out_pdf)?;
    let out_info = pdf_engine.validate_pdf(&out_pdf)?;
    Ok(PreparedSingleOutput {
        temp_dir,
        prepared_pdf: out_pdf,
        source_paths: vec![input.original_path],
        page_count: out_info.page_count,
    })
}

/// Reorder pages across one or more PDFs in exact chosen page order.
#[allow(clippy::too_many_arguments)]
pub fn run_reorder_pages<S: MalwareScanner, E: PdfEngine>(
    mut catalog: Option<&mut Catalog>,
    checker: &DocumentChecker<S>,
    pdf_engine: &E,
    temp_store: &TempJobStore,
    sources: &[PathBuf],
    page_plan: &[PageRef],
    confirmations: &[OneTimeConfirmation],
    signed_confirmation: Option<&SignedInputConfirmation>,
) -> Result<PreparedSingleOutput, WorkflowError> {
    if sources.is_empty() || page_plan.is_empty() {
        return Err(WorkflowError::InvalidOperation(
            "Reorder requires at least one source and one page".to_string(),
        ));
    }
    let mut original_paths = Vec::with_capacity(sources.len());
    let mut snapshots = Vec::with_capacity(sources.len());
    let conf = confirmations
        .iter()
        .find(|c| c.action == ActionKind::ReorderPages);
    for src in sources {
        let input = gate_single_input(
            catalog.as_deref_mut(),
            checker,
            src,
            ActionKind::ReorderPages,
            conf,
        )?;
        original_paths.push(input.original_path);
        snapshots.push(input.snapshot_path);
    }

    enforce_signed_and_protected(
        &original_paths,
        &snapshots,
        "Reorder pages",
        signed_confirmation,
        false,
        true,
        None,
    )?;

    let temp_dir = temp_store.create_job_dir("reorder-pages")?;
    let out_pdf = temp_dir.file_path("reordered.pdf");
    assemble_page_plan(&snapshots, page_plan, &out_pdf)?;
    let out_info = pdf_engine.validate_pdf(&out_pdf)?;
    Ok(PreparedSingleOutput {
        temp_dir,
        prepared_pdf: out_pdf,
        source_paths: original_paths,
        page_count: out_info.page_count,
    })
}

pub(crate) fn gate_single_input<S: MalwareScanner>(
    catalog: Option<&mut Catalog>,
    checker: &DocumentChecker<S>,
    path: &Path,
    action: ActionKind,
    confirmation: Option<&OneTimeConfirmation>,
) -> Result<tss_checks::StableInput, WorkflowError> {
    match checker.check_for_action(catalog, path, action, confirmation)? {
        OpeningDecision::Permitted { input, .. } => Ok(input),
        OpeningDecision::BlockedThreat {
            original_path,
            threat_name,
        } => Err(WorkflowError::ThreatBlocked {
            path: original_path,
            threat_name,
        }),
        OpeningDecision::NeedsConfirmation { input, action, .. } => {
            Err(WorkflowError::ConfirmationRequired {
                path: input.original_path,
                sha256: input.identity.sha256,
                action: action.label(),
            })
        }
        OpeningDecision::RejectedUnsupported {
            original_path,
            reason,
        } => Err(WorkflowError::UnsupportedInput {
            path: original_path,
            reason,
        }),
    }
}

pub(crate) fn enforce_signed_and_protected(
    originals: &[PathBuf],
    snapshots: &[PathBuf],
    action_label: &str,
    signed_confirmation: Option<&SignedInputConfirmation>,
    any_password_protected: bool,
    output_supports_pdf_password: bool,
    protected_choice: Option<&ProtectedCopyChoice>,
) -> Result<(), WorkflowError> {
    let mut signed_inputs = Vec::new();
    for (orig, snap) in originals.iter().zip(snapshots.iter()) {
        if detect_digital_signature(snap)? {
            signed_inputs.push(orig.clone());
        }
    }
    if !signed_inputs.is_empty() {
        let confirmed = signed_confirmation.is_some_and(|c| c.covers_all(&signed_inputs));
        if !confirmed {
            return Err(WorkflowError::SignedInputConfirmationRequired {
                signed_paths: signed_inputs,
                action: action_label.to_string(),
            });
        }
    }
    validate_protected_copy_choice(
        any_password_protected,
        output_supports_pdf_password,
        protected_choice,
    )
    .map_err(WorkflowError::ProtectedCopyConfirmationRequired)?;
    Ok(())
}
