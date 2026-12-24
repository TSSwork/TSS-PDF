use crate::CoreError;
use std::fs;
use std::path::{Path, PathBuf};

/// Detects whether a PDF contains a digital signature dictionary (`/Type /Sig` or `/ByteRange`).
/// Note: Signature detection alone does not establish signer identity or validity.
pub fn detect_digital_signature(pdf_path: &Path) -> Result<bool, CoreError> {
    let bytes = fs::read(pdf_path)?;
    let has_sig =
        bytes.windows(4).any(|w| w == b"/Sig") && bytes.windows(10).any(|w| w == b"/ByteRange");
    Ok(has_sig)
}

/// Detects whether a PDF contains an encryption dictionary (`/Encrypt`).
pub fn detect_pdf_encryption(pdf_path: &Path) -> Result<bool, CoreError> {
    let bytes = fs::read(pdf_path)?;
    Ok(bytes.windows(8).any(|w| w == b"/Encrypt"))
}

/// Confirmation for processing one or more digitally signed PDF inputs into a separate derived copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedInputConfirmation {
    pub confirmed_paths: Vec<PathBuf>,
    pub action_label: String,
}

impl SignedInputConfirmation {
    pub fn covers_all(&self, signed_inputs: &[PathBuf]) -> bool {
        signed_inputs
            .iter()
            .all(|p| self.confirmed_paths.iter().any(|c| c == p))
    }
}

/// Output protection choice when any input required an opening password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtectedCopyChoice {
    /// Default for derived ordinary PDFs: protect with a newly chosen opening password.
    ProtectNewPdf {
        new_password: String,
        confirm_password: String,
    },
    /// Explicit confirmation required to write an unprotected PDF, JPG, or Office export.
    SaveWithoutPassword { explicit_confirmation: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtectedCopyDecision {
    ApplyPassword(String),
    WriteUnprotected,
}

/// Validates the user's protected-copy choice. Never silently falls back to unprotected output.
pub fn validate_protected_copy_choice(
    any_input_password_protected: bool,
    output_supports_pdf_password: bool,
    choice: Option<&ProtectedCopyChoice>,
) -> Result<ProtectedCopyDecision, String> {
    if !any_input_password_protected {
        return Ok(ProtectedCopyDecision::WriteUnprotected);
    }

    let Some(choice) = choice else {
        return Err(
            "Input was password-protected. Choose a new opening password or explicitly confirm saving without protection."
                .to_string(),
        );
    };

    match choice {
        ProtectedCopyChoice::ProtectNewPdf {
            new_password,
            confirm_password,
        } => {
            if !output_supports_pdf_password {
                return Err(
                    "This export format does not support PDF password protection; confirm Save without password to continue."
                        .to_string(),
                );
            }
            if new_password.is_empty() {
                return Err("Opening password cannot be empty.".to_string());
            }
            if new_password != confirm_password {
                return Err("Opening password and confirmation do not match.".to_string());
            }
            Ok(ProtectedCopyDecision::ApplyPassword(new_password.clone()))
        }
        ProtectedCopyChoice::SaveWithoutPassword {
            explicit_confirmation,
        } => {
            if !explicit_confirmation {
                return Err(
                    "Explicit confirmation is required to save a copy without password protection."
                        .to_string(),
                );
            }
            Ok(ProtectedCopyDecision::WriteUnprotected)
        }
    }
}
