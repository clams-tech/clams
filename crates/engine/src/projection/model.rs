#![doc = "`JournalCsvReceipt`: the result of a durable journal CSV publication."]

use super::{PathBuf, ReportStatus};

#[doc = r" Result of a durable CSV publication."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalCsvReceipt {
    #[doc = r" Published destination."]
    pub destination: PathBuf,
    #[doc = r" Previous destination retained for recovery, if one existed."]
    pub preserved_previous: Option<PathBuf>,
    #[doc = r" Status encoded on every CSV record."]
    pub report_status: ReportStatus,
    #[doc = r" Effective source coverage encoded on every CSV record."]
    pub input_coverage: super::InputCoverage,
    #[doc = r" Number of whole journals exported."]
    pub journal_count: u64,
    #[doc = r" Number of posting rows exported."]
    pub row_count: u64,
    #[doc = r" Number of retained build-issue evidence records exported."]
    pub issue_count: u64,
    #[doc = r" Whether retained evidence counts equal the artifact's declared counts."]
    pub issue_evidence_complete: bool,
    #[doc = r" Exact durable CSV byte length."]
    pub file_bytes: u64,
}
