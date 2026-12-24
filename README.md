# TSS PDF v1.0

Offline desktop PDF workspace for staff handling sensitive records in English, Sinhala (`සිංහල`), and Tamil (`தமிழ்`).

## Workspace Crates

- `crates/core` — File identity (SHA-256), content-based format detection, atomic save & overwrite protection, digital signature & password-protected copy policies, job-scoped temporary cleanup.
- `crates/i18n` — Complete offline UI translations for English, Sinhala, and Tamil with 100% key coverage tests.
- `crates/settings` — Per-OS-user preferences store with schema backup/migration, 8 categories, alias-aware search across languages, reset with Undo, and separate recent activity store.
- `crates/catalog` — Local SQLite catalog (sources, pins, overlap deduplication, tags, exclusions, metadata-only discovery).
- `crates/checks` — Stable snapshot intake, local ClamAV adapter (`clamscan`), reusable exact-version check cache, one-time named-action confirmations, and USB ClamAV definition importer with validation & rollback.
- `crates/engines` — PDF engine (`lopdf` + optional `qpdf` adapter), OCR engine (`TesseractAdapter` + offline `.traineddata` pack manager + invisible text layer writer), Office conversion (`LibreOfficeAdapter`), JPG↔PDF, sandboxed Local HTML→PDF, OOXML `.docx`/`.xlsx`/`.pptx` writers, and PDF/A `VeraPdfAdapter`.
- `crates/workflows` — Checked Merge, Split/Remove/Extract/Reorder, Compress/Repair/OCR, Checked Reader & Print, all 10 Conversions, and Receive PDF from phone (short-lived one-use QR/HTTP receiver).
- `crates/ui` — Finder-like Library & Tool UI controller (wide 1366×768 docked and compact 1024×768 drawer layouts, selection rules, Library context restoration).
- `crates/app` — `tss-pdf` binary (`checked-merge`, `pilot-smoke`, `about`).

## Local Offline Verification

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo run --locked -p tss-pdf -- pilot-smoke
```
