use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    English,
    Sinhala,
    Tamil,
}

impl Language {
    pub const ALL: [Language; 3] = [Language::English, Language::Sinhala, Language::Tamil];

    /// Native script display name for first-launch picker: English · සිංහල · தமிழ்
    pub fn native_name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Sinhala => "සිංහල",
            Language::Tamil => "தமிழ்",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Sinhala => "si",
            Language::Tamil => "ta",
        }
    }

    pub fn suggest_from_locale(locale: &str) -> Self {
        let lower = locale.to_ascii_lowercase();
        if lower.starts_with("si") {
            Language::Sinhala
        } else if lower.starts_with("ta") {
            Language::Tamil
        } else {
            Language::English
        }
    }
}

/// Complete v1.0 UI string keys covering desktop shell, Document Checks, Reader,
/// Organize, Optimize/OCR, Conversions, Settings, and the local Phone upload page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextKey {
    AppTitle,
    FirstLaunchChooseLanguage,
    ContinueToLibrary,
    AllFiles,
    Locations,
    FileTypes,
    Tags,
    AddLocation,
    AddFiles,
    Tools,
    Filter,
    Details,
    Activity,
    Settings,
    BackToLibrary,
    Preview,
    Open,
    Cancel,
    SaveAs,
    Save,
    Retry,
    Done,
    // Document Checks
    CheckNotChecked,
    CheckChecking,
    CheckNoKnownThreats,
    CheckIncomplete,
    CheckThreatDetected,
    OpenAnyway,
    PasswordRequired,
    UnlockAndCheck,
    // Reader & Print
    FindInDocument,
    NoMatchesFound,
    NoSearchableTextRunOcr,
    Print,
    PrintCurrentPage,
    PrintPageRange,
    PrintAllPages,
    // Organize
    OrganizePdf,
    MergePdfs,
    SplitPdf,
    RemovePages,
    ExtractPages,
    ReorderPages,
    // Optimize & OCR
    CompressPdf,
    RepairPdf,
    OcrPdf,
    RunOcr,
    SaveSearchablePdf,
    SavePartialResult,
    AlreadySearchable,
    // Conversions
    ConvertToPdf,
    ConvertFromPdf,
    ExcelToPdf,
    FitToPageWidth,
    ConvertToPdfA,
    SavePdfA,
    // Phone Receive (desktop + phone browser page)
    ReceiveFromPhone,
    PhoneChoosePdf,
    PhoneSendPdf,
    PhoneSentToComputer,
    PhoneDeliveryNotConfirmed,
    PhoneUseCableOrLocalImport,
    PhoneAddToLibrary,
    PhoneOpenInOrganize,
    // Settings categories
    SettingsGeneralAppearance,
    SettingsLibrary,
    SettingsToolsSaving,
    SettingsDocumentChecks,
    SettingsOcrLanguages,
    SettingsReceivePhone,
    SettingsPerformanceStorage,
    SettingsAboutUpdates,
    ResetToDefault,
    RestorePageDefaults,
    Undo,
    // Protection & Signatures
    ProtectNewPdf,
    SaveWithoutPassword,
    SignedInputWarning,
    CreateSeparateCopy,
}

impl TextKey {
    pub const ALL: &'static [TextKey] = &[
        TextKey::AppTitle,
        TextKey::FirstLaunchChooseLanguage,
        TextKey::ContinueToLibrary,
        TextKey::AllFiles,
        TextKey::Locations,
        TextKey::FileTypes,
        TextKey::Tags,
        TextKey::AddLocation,
        TextKey::AddFiles,
        TextKey::Tools,
        TextKey::Filter,
        TextKey::Details,
        TextKey::Activity,
        TextKey::Settings,
        TextKey::BackToLibrary,
        TextKey::Preview,
        TextKey::Open,
        TextKey::Cancel,
        TextKey::SaveAs,
        TextKey::Save,
        TextKey::Retry,
        TextKey::Done,
        TextKey::CheckNotChecked,
        TextKey::CheckChecking,
        TextKey::CheckNoKnownThreats,
        TextKey::CheckIncomplete,
        TextKey::CheckThreatDetected,
        TextKey::OpenAnyway,
        TextKey::PasswordRequired,
        TextKey::UnlockAndCheck,
        TextKey::FindInDocument,
        TextKey::NoMatchesFound,
        TextKey::NoSearchableTextRunOcr,
        TextKey::Print,
        TextKey::PrintCurrentPage,
        TextKey::PrintPageRange,
        TextKey::PrintAllPages,
        TextKey::OrganizePdf,
        TextKey::MergePdfs,
        TextKey::SplitPdf,
        TextKey::RemovePages,
        TextKey::ExtractPages,
        TextKey::ReorderPages,
        TextKey::CompressPdf,
        TextKey::RepairPdf,
        TextKey::OcrPdf,
        TextKey::RunOcr,
        TextKey::SaveSearchablePdf,
        TextKey::SavePartialResult,
        TextKey::AlreadySearchable,
        TextKey::ConvertToPdf,
        TextKey::ConvertFromPdf,
        TextKey::ExcelToPdf,
        TextKey::FitToPageWidth,
        TextKey::ConvertToPdfA,
        TextKey::SavePdfA,
        TextKey::ReceiveFromPhone,
        TextKey::PhoneChoosePdf,
        TextKey::PhoneSendPdf,
        TextKey::PhoneSentToComputer,
        TextKey::PhoneDeliveryNotConfirmed,
        TextKey::PhoneUseCableOrLocalImport,
        TextKey::PhoneAddToLibrary,
        TextKey::PhoneOpenInOrganize,
        TextKey::SettingsGeneralAppearance,
        TextKey::SettingsLibrary,
        TextKey::SettingsToolsSaving,
        TextKey::SettingsDocumentChecks,
        TextKey::SettingsOcrLanguages,
        TextKey::SettingsReceivePhone,
        TextKey::SettingsPerformanceStorage,
        TextKey::SettingsAboutUpdates,
        TextKey::ResetToDefault,
        TextKey::RestorePageDefaults,
        TextKey::Undo,
        TextKey::ProtectNewPdf,
        TextKey::SaveWithoutPassword,
        TextKey::SignedInputWarning,
        TextKey::CreateSeparateCopy,
    ];
}

pub fn t(lang: Language, key: TextKey) -> &'static str {
    match lang {
        Language::English => en(key),
        Language::Sinhala => si(key),
        Language::Tamil => ta(key),
    }
}

fn en(key: TextKey) -> &'static str {
    match key {
        TextKey::AppTitle => "TSS PDF",
        TextKey::FirstLaunchChooseLanguage => "Choose your language",
        TextKey::ContinueToLibrary => "Continue to Library",
        TextKey::AllFiles => "All files",
        TextKey::Locations => "Locations",
        TextKey::FileTypes => "File types",
        TextKey::Tags => "Tags",
        TextKey::AddLocation => "Add location",
        TextKey::AddFiles => "Add files",
        TextKey::Tools => "Tools",
        TextKey::Filter => "Filter",
        TextKey::Details => "Details",
        TextKey::Activity => "Activity",
        TextKey::Settings => "Settings",
        TextKey::BackToLibrary => "Back to Library",
        TextKey::Preview => "Preview",
        TextKey::Open => "Open",
        TextKey::Cancel => "Cancel",
        TextKey::SaveAs => "Save As",
        TextKey::Save => "Save",
        TextKey::Retry => "Retry",
        TextKey::Done => "Done",
        TextKey::CheckNotChecked => "Not checked",
        TextKey::CheckChecking => "Checking",
        TextKey::CheckNoKnownThreats => "No known threats detected",
        TextKey::CheckIncomplete => "Check incomplete",
        TextKey::CheckThreatDetected => "Threat detected",
        TextKey::OpenAnyway => "Open anyway",
        TextKey::PasswordRequired => "Password required",
        TextKey::UnlockAndCheck => "Unlock and check",
        TextKey::FindInDocument => "Find in document",
        TextKey::NoMatchesFound => "No matches found",
        TextKey::NoSearchableTextRunOcr => {
            "No searchable text found on this page. Run OCR to make it searchable."
        }
        TextKey::Print => "Print",
        TextKey::PrintCurrentPage => "Current page",
        TextKey::PrintPageRange => "Page range",
        TextKey::PrintAllPages => "All pages",
        TextKey::OrganizePdf => "Organize PDF",
        TextKey::MergePdfs => "Merge PDFs",
        TextKey::SplitPdf => "Split PDF",
        TextKey::RemovePages => "Remove pages",
        TextKey::ExtractPages => "Extract pages",
        TextKey::ReorderPages => "Reorder pages",
        TextKey::CompressPdf => "Compress PDF",
        TextKey::RepairPdf => "Repair PDF",
        TextKey::OcrPdf => "OCR PDF",
        TextKey::RunOcr => "Run OCR",
        TextKey::SaveSearchablePdf => "Save searchable PDF",
        TextKey::SavePartialResult => "Save partial result",
        TextKey::AlreadySearchable => "Already searchable",
        TextKey::ConvertToPdf => "Convert to PDF",
        TextKey::ConvertFromPdf => "Convert from PDF",
        TextKey::ExcelToPdf => "Excel to PDF",
        TextKey::FitToPageWidth => "Fit to page width",
        TextKey::ConvertToPdfA => "Convert to PDF/A",
        TextKey::SavePdfA => "Save PDF/A",
        TextKey::ReceiveFromPhone => "Receive PDF from phone",
        TextKey::PhoneChoosePdf => "Choose PDF",
        TextKey::PhoneSendPdf => "Send PDF",
        TextKey::PhoneSentToComputer => "Sent to this computer",
        TextKey::PhoneDeliveryNotConfirmed => {
            "Delivery not confirmed. Check the desktop before sending again."
        }
        TextKey::PhoneUseCableOrLocalImport => "Use cable or local import",
        TextKey::PhoneAddToLibrary => "Add to library",
        TextKey::PhoneOpenInOrganize => "Open in Organize PDF",
        TextKey::SettingsGeneralAppearance => "General & Appearance",
        TextKey::SettingsLibrary => "Library",
        TextKey::SettingsToolsSaving => "Tools & Saving",
        TextKey::SettingsDocumentChecks => "Document Checks",
        TextKey::SettingsOcrLanguages => "OCR Languages",
        TextKey::SettingsReceivePhone => "Receive from Phone",
        TextKey::SettingsPerformanceStorage => "Performance & Storage",
        TextKey::SettingsAboutUpdates => "About & Updates",
        TextKey::ResetToDefault => "Reset to default",
        TextKey::RestorePageDefaults => "Restore page defaults",
        TextKey::Undo => "Undo",
        TextKey::ProtectNewPdf => "Protect new PDF",
        TextKey::SaveWithoutPassword => "Save without password",
        TextKey::SignedInputWarning => {
            "This document contains a digital signature. The signature applies only to the original document."
        }
        TextKey::CreateSeparateCopy => "Create separate copy",
    }
}

fn si(key: TextKey) -> &'static str {
    match key {
        TextKey::AppTitle => "TSS PDF",
        TextKey::FirstLaunchChooseLanguage => "ඔබේ භාෂාව තෝරන්න",
        TextKey::ContinueToLibrary => "ලේඛන පුස්තකාලයට යන්න",
        TextKey::AllFiles => "සියලුම ගොනු",
        TextKey::Locations => "ස්ථාන",
        TextKey::FileTypes => "ගොනු වර්ග",
        TextKey::Tags => "ටැග්",
        TextKey::AddLocation => "ස්ථානයක් එක් කරන්න",
        TextKey::AddFiles => "ගොනු එක් කරන්න",
        TextKey::Tools => "මෙවලම්",
        TextKey::Filter => "පෙරහන",
        TextKey::Details => "විස්තර",
        TextKey::Activity => "ක්‍රියාකාරකම්",
        TextKey::Settings => "සැකසුම්",
        TextKey::BackToLibrary => "පුස්තකාලයට ආපසු",
        TextKey::Preview => "පෙරදසුන",
        TextKey::Open => "විවෘත කරන්න",
        TextKey::Cancel => "අවලංගු කරන්න",
        TextKey::SaveAs => "ලෙස සුරකින්න",
        TextKey::Save => "සුරකින්න",
        TextKey::Retry => "නැවත උත්සාහ කරන්න",
        TextKey::Done => "අවසන්",
        TextKey::CheckNotChecked => "පරීක්ෂා කර නැත",
        TextKey::CheckChecking => "පරීක්ෂා කරමින් පවතී",
        TextKey::CheckNoKnownThreats => "හඳුනාගත් තර්ජන නොමැත",
        TextKey::CheckIncomplete => "පරීක්ෂාව අසම්පූර්ණයි",
        TextKey::CheckThreatDetected => "තර්ජනයක් හඳුනා ගන්නා ලදී",
        TextKey::OpenAnyway => "කෙසේ හෝ විවෘත කරන්න",
        TextKey::PasswordRequired => "මුරපදය අවශ්‍යයි",
        TextKey::UnlockAndCheck => "අගුළු ඇර පරීක්ෂා කරන්න",
        TextKey::FindInDocument => "ලේඛනයේ සොයන්න",
        TextKey::NoMatchesFound => "ගැළපීම් හමු නොවීය",
        TextKey::NoSearchableTextRunOcr => "මෙම පිටුවේ සෙවිය හැකි පෙළ නොමැත. OCR ක්‍රියාත්මක කරන්න.",
        TextKey::Print => "මුද්‍රණය කරන්න",
        TextKey::PrintCurrentPage => "වත්මන් පිටුව",
        TextKey::PrintPageRange => "පිටු පරාසය",
        TextKey::PrintAllPages => "සියලුම පිටු",
        TextKey::OrganizePdf => "PDF සංවිධානය කරන්න",
        TextKey::MergePdfs => "PDF එක් කරන්න",
        TextKey::SplitPdf => "PDF බෙදන්න",
        TextKey::RemovePages => "පිටු ඉවත් කරන්න",
        TextKey::ExtractPages => "පිටු උපුටා ගන්න",
        TextKey::ReorderPages => "පිටු අනුපිළිවෙල වෙනස් කරන්න",
        TextKey::CompressPdf => "PDF සම්පීඩනය කරන්න",
        TextKey::RepairPdf => "PDF අලුත්වැඩියා කරන්න",
        TextKey::OcrPdf => "OCR PDF",
        TextKey::RunOcr => "OCR ක්‍රියාත්මක කරන්න",
        TextKey::SaveSearchablePdf => "සෙවිය හැකි PDF සුරකින්න",
        TextKey::SavePartialResult => "අර්ධ ප්‍රතිඵලය සුරකින්න",
        TextKey::AlreadySearchable => "දැනටමත් සෙවිය හැකිය",
        TextKey::ConvertToPdf => "PDF බවට පරිවර්තනය කරන්න",
        TextKey::ConvertFromPdf => "PDF වෙතින් පරිවර්තනය කරන්න",
        TextKey::ExcelToPdf => "Excel සිට PDF දක්වා",
        TextKey::FitToPageWidth => "පිටුවේ පළලට ගළපන්න",
        TextKey::ConvertToPdfA => "PDF/A බවට පරිවර්තනය කරන්න",
        TextKey::SavePdfA => "PDF/A සුරකින්න",
        TextKey::ReceiveFromPhone => "දුරකථනයෙන් PDF ලබා ගන්න",
        TextKey::PhoneChoosePdf => "PDF තෝරන්න",
        TextKey::PhoneSendPdf => "PDF යවන්න",
        TextKey::PhoneSentToComputer => "මෙම පරිගණකයට යවන ලදී",
        TextKey::PhoneDeliveryNotConfirmed => "බෙදාහැරීම තහවුරු නොවීය. නැවත යැවීමට පෙර පරිගණකය පරීක්ෂා කරන්න.",
        TextKey::PhoneUseCableOrLocalImport => "කේබලය හෝ දේශීය ආනයනය භාවිතා කරන්න",
        TextKey::PhoneAddToLibrary => "පුස්තකාලයට එක් කරන්න",
        TextKey::PhoneOpenInOrganize => "PDF සංවිධානය තුළ විවෘත කරන්න",
        TextKey::SettingsGeneralAppearance => "සාමාන්‍ය සහ පෙනුම",
        TextKey::SettingsLibrary => "පුස්තකාලය",
        TextKey::SettingsToolsSaving => "මෙවලම් සහ සුරැකීම",
        TextKey::SettingsDocumentChecks => "ලේඛන පරීක්ෂා කිරීම්",
        TextKey::SettingsOcrLanguages => "OCR භාෂා",
        TextKey::SettingsReceivePhone => "දුරකථනයෙන් ලබා ගැනීම",
        TextKey::SettingsPerformanceStorage => "කාර්යසාධනය සහ ආචයනය",
        TextKey::SettingsAboutUpdates => "පිළිබඳව සහ යාවත්කාලීන කිරීම්",
        TextKey::ResetToDefault => "පෙරනිමියට යළි පිහිටුවන්න",
        TextKey::RestorePageDefaults => "පිටු පෙරනිමි ප්‍රතිස්ථාපනය කරන්න",
        TextKey::Undo => "අහෝසි කරන්න",
        TextKey::ProtectNewPdf => "නව PDF මුරපදයකින් ආරක්ෂා කරන්න",
        TextKey::SaveWithoutPassword => "මුරපදය නොමැතිව සුරකින්න",
        TextKey::SignedInputWarning => "මෙම ලේඛනයේ ඩිජිටල් අත්සනක් ඇත. අත්සන මුල් ලේඛනයට පමණක් අදාළ වේ.",
        TextKey::CreateSeparateCopy => "වෙනම පිටපතක් සාදන්න",
    }
}

fn ta(key: TextKey) -> &'static str {
    match key {
        TextKey::AppTitle => "TSS PDF",
        TextKey::FirstLaunchChooseLanguage => "உங்கள் மொழியைத் தேர்ந்தெடுக்கவும்",
        TextKey::ContinueToLibrary => "ஆவண நூலகத்திற்குச் செல்லவும்",
        TextKey::AllFiles => "அனைத்து கோப்புகள்",
        TextKey::Locations => "இடங்கள்",
        TextKey::FileTypes => "கோப்பு வகைகள்",
        TextKey::Tags => "குறிச்சொற்கள்",
        TextKey::AddLocation => "இடத்தைச் சேர்",
        TextKey::AddFiles => "கோப்புகளைச் சேர்",
        TextKey::Tools => "கருவிகள்",
        TextKey::Filter => "வடிகட்டி",
        TextKey::Details => "விவரங்கள்",
        TextKey::Activity => "செயல்பாடு",
        TextKey::Settings => "அமைப்புகள்",
        TextKey::BackToLibrary => "நூலகத்திற்குத் திரும்பு",
        TextKey::Preview => "முன்னோட்டம்",
        TextKey::Open => "திற",
        TextKey::Cancel => "ரத்து செய்",
        TextKey::SaveAs => "இவ்வாறு சேமி",
        TextKey::Save => "சேமி",
        TextKey::Retry => "மீண்டும் முயற்சி",
        TextKey::Done => "முடிந்தது",
        TextKey::CheckNotChecked => "சரிபார்க்கப்படவில்லை",
        TextKey::CheckChecking => "சரிபார்க்கப்படுகிறது",
        TextKey::CheckNoKnownThreats => "அறியப்பட்ட அச்சுறுத்தல்கள் இல்லை",
        TextKey::CheckIncomplete => "சரிபார்ப்பு முழுமையடையவில்லை",
        TextKey::CheckThreatDetected => "அச்சுறுத்தல் கண்டறியப்பட்டது",
        TextKey::OpenAnyway => "எப்படியும் திற",
        TextKey::PasswordRequired => "கடவுச்சொல் தேவை",
        TextKey::UnlockAndCheck => "திறந்து சரிபார்",
        TextKey::FindInDocument => "ஆவணத்தில் தேடு",
        TextKey::NoMatchesFound => "பொருத்தங்கள் இல்லை",
        TextKey::NoSearchableTextRunOcr => "இந்தப் பக்கத்தில் தேடக்கூடிய உரை இல்லை. OCR இயக்கவும்.",
        TextKey::Print => "அச்சிடு",
        TextKey::PrintCurrentPage => "தற்போதைய பக்கம்",
        TextKey::PrintPageRange => "பக்க வரம்பு",
        TextKey::PrintAllPages => "அனைத்து பக்கங்கள்",
        TextKey::OrganizePdf => "PDF ஒழுங்கமை",
        TextKey::MergePdfs => "PDF இணை",
        TextKey::SplitPdf => "PDF பிரி",
        TextKey::RemovePages => "பக்கங்களை நீக்கு",
        TextKey::ExtractPages => "பக்கங்களைப் பிரித்தெடு",
        TextKey::ReorderPages => "பக்கங்களை மறுவரிசைப்படுத்து",
        TextKey::CompressPdf => "PDF சுருக்கு",
        TextKey::RepairPdf => "PDF பழுதுபார்",
        TextKey::OcrPdf => "OCR PDF",
        TextKey::RunOcr => "OCR இயக்கு",
        TextKey::SaveSearchablePdf => "தேடக்கூடிய PDF சேமி",
        TextKey::SavePartialResult => "பகுதி முடிவைச் சேமி",
        TextKey::AlreadySearchable => "ஏற்கனவே தேடக்கூடியது",
        TextKey::ConvertToPdf => "PDF ஆக மாற்று",
        TextKey::ConvertFromPdf => "PDF இலிருந்து மாற்று",
        TextKey::ExcelToPdf => "Excel இலிருந்து PDF",
        TextKey::FitToPageWidth => "பக்க அகலத்திற்குப் பொருத்து",
        TextKey::ConvertToPdfA => "PDF/A ஆக மாற்று",
        TextKey::SavePdfA => "PDF/A சேமி",
        TextKey::ReceiveFromPhone => "தொலைபேசியிலிருந்து PDF பெறு",
        TextKey::PhoneChoosePdf => "PDF தேர்ந்தெடு",
        TextKey::PhoneSendPdf => "PDF அனுப்பு",
        TextKey::PhoneSentToComputer => "இந்தக் கணினிக்கு அனுப்பப்பட்டது",
        TextKey::PhoneDeliveryNotConfirmed => {
            "விநியோகம் உறுதிப்படுத்தப்படவில்லை. மீண்டும் அனுப்புவதற்கு முன் கணினியைச் சரிபார்க்கவும்."
        }
        TextKey::PhoneUseCableOrLocalImport => "கேபிள் அல்லது உள்ளூர் இறக்குமதியைப் பயன்படுத்தவும்",
        TextKey::PhoneAddToLibrary => "நூலகத்தில் சேர்",
        TextKey::PhoneOpenInOrganize => "PDF ஒழுங்கமையில் திற",
        TextKey::SettingsGeneralAppearance => "பொது மற்றும் தோற்றம்",
        TextKey::SettingsLibrary => "நூலகம்",
        TextKey::SettingsToolsSaving => "கருவிகள் மற்றும் சேமிப்பு",
        TextKey::SettingsDocumentChecks => "ஆவண சரிபார்ப்புகள்",
        TextKey::SettingsOcrLanguages => "OCR மொழிகள்",
        TextKey::SettingsReceivePhone => "தொலைபேசியிலிருந்து பெறுதல்",
        TextKey::SettingsPerformanceStorage => "செயல்திறன் மற்றும் சேமிப்பகம்",
        TextKey::SettingsAboutUpdates => "பற்றி மற்றும் புதுப்பிப்புகள்",
        TextKey::ResetToDefault => "இயல்புநிலைக்கு மீட்டமை",
        TextKey::RestorePageDefaults => "பக்க இயல்புநிலைகளை மீட்டெடு",
        TextKey::Undo => "செயல்தவிர்",
        TextKey::ProtectNewPdf => "புதிய PDF-ஐக் கடவுச்சொல்லால் பாதுகா",
        TextKey::SaveWithoutPassword => "கடவுச்சொல் இல்லாமல் சேமி",
        TextKey::SignedInputWarning => {
            "இந்த ஆவணத்தில் டிஜிட்டல் கையொப்பம் உள்ளது. கையொப்பம் அசல் ஆவணத்திற்கு மட்டுமே பொருந்தும்."
        }
        TextKey::CreateSeparateCopy => "தனி நகலை உருவாக்கு",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_three_languages_have_100_percent_non_empty_translation_coverage() {
        for &lang in &Language::ALL {
            for &key in TextKey::ALL {
                let value = t(lang, key);
                assert!(
                    !value.trim().is_empty(),
                    "missing translation for {:?} in {:?}",
                    key,
                    lang
                );
            }
        }
        assert_eq!(Language::English.native_name(), "English");
        assert_eq!(Language::Sinhala.native_name(), "සිංහල");
        assert_eq!(Language::Tamil.native_name(), "தமிழ்");
    }

    #[test]
    fn locale_suggestion_picks_supported_language_or_english() {
        assert_eq!(
            Language::suggest_from_locale("si_LK.UTF-8"),
            Language::Sinhala
        );
        assert_eq!(
            Language::suggest_from_locale("ta_LK.UTF-8"),
            Language::Tamil
        );
        assert_eq!(
            Language::suggest_from_locale("en_US.UTF-8"),
            Language::English
        );
        assert_eq!(
            Language::suggest_from_locale("fr_FR.UTF-8"),
            Language::English
        );
    }
}
