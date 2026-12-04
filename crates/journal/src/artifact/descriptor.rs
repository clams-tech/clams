#![doc = "Journal artifact coverage and version descriptors."]
use super::{ArtifactError, Deserialize, Serialize, validate_artifact_id, validate_label};

#[doc = r" Completeness of the source scope represented by an artifact."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactCoverage {
    #[doc = r" The whole declared source scope was observed and validated."]
    Complete,
    #[doc = r" The artifact covers only a declared subset or unfinished scan."]
    Partial,
    #[doc = r" The caller cannot prove what portion of the source scope was covered."]
    Unknown,
}

impl ArtifactCoverage {
    #[doc = "Stable lowercase coverage name for report presentation."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::Unknown => "unknown",
        }
    }
}

#[doc = r" Decoder, normalization, and accounting policy revisions bound to an artifact."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactVersions {
    #[doc = r" Version of the source decoder used to prepare inputs."]
    pub decoder: String,
    #[doc = r" Version of the canonical normalization rules."]
    pub normalization: String,
    #[doc = r" Version of the accounting policy/rules."]
    pub policy: String,
}

impl ArtifactVersions {
    #[doc = r" Creates non-empty, bounded version labels."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid-label error for empty, oversized, or control-containing labels."]
    pub fn try_new(
        decoder: impl Into<String>,
        normalization: impl Into<String>,
        policy: impl Into<String>,
    ) -> Result<Self, ArtifactError> {
        let versions = Self {
            decoder: decoder.into(),
            normalization: normalization.into(),
            policy: policy.into(),
        };
        validate_label("decoder version", &versions.decoder)?;
        validate_label("normalization version", &versions.normalization)?;
        validate_label("policy version", &versions.policy)?;
        Ok(versions)
    }
}

#[doc = r" Immutable identity and revision evidence supplied before generation writing."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactDescriptor {
    #[doc = r" Filesystem-safe stable artifact identity."]
    pub artifact_id: String,
    #[doc = r" Versions that affect the produced journal facts."]
    pub versions: ArtifactVersions,
    #[doc = r" Completeness of the represented source scope."]
    pub coverage: ArtifactCoverage,
    #[doc = r" Number of durable issues associated with the build."]
    pub issue_count: u64,
}

impl ArtifactDescriptor {
    #[doc = r" Validates a descriptor before any file is created."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid-artifact-identity or invalid-label error when the artifact or version fields are malformed."]
    pub fn validate(&self) -> Result<(), ArtifactError> {
        validate_artifact_id(&self.artifact_id)?;
        validate_label("decoder version", &self.versions.decoder)?;
        validate_label("normalization version", &self.versions.normalization)?;
        validate_label("policy version", &self.versions.policy)
    }
}

#[doc = r" Explicit resource bounds for one immutable generation operation."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtifactLimits {
    #[doc = r" Maximum journals in the generation."]
    pub max_journals: u64,
    #[doc = r" Maximum total posting rows."]
    pub max_rows: u64,
    #[doc = r" Maximum postings accepted in one indivisible journal."]
    pub max_postings_per_journal: usize,
    #[doc = r" Maximum posting rows staged in one bounded write batch."]
    pub batch_rows: usize,
    #[doc = r" Maximum exact frame bytes for one journal."]
    pub max_encoded_bytes_per_journal: usize,
    #[doc = r" Maximum estimated encoded bytes staged in one write transaction."]
    pub max_batch_bytes: usize,
    #[doc = r" Maximum accepted finalized generation file size."]
    pub max_file_bytes: u64,
}

impl ArtifactLimits {
    #[doc = r" Constructs explicit resource bounds for one immutable generation operation."]
    #[must_use]
    pub const fn new(
        max_journals: u64,
        max_rows: u64,
        max_postings_per_journal: usize,
        batch_rows: usize,
        max_encoded_bytes_per_journal: usize,
        max_batch_bytes: usize,
        max_file_bytes: u64,
    ) -> Self {
        Self {
            max_journals,
            max_rows,
            max_postings_per_journal,
            batch_rows,
            max_encoded_bytes_per_journal,
            max_batch_bytes,
            max_file_bytes,
        }
    }
    #[doc = r" Validates non-zero bounds and whole-journal batching compatibility."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-limit errors for zero bounds, a per-journal posting count exceeding the batch size, or unsupported allocation limits."]
    pub fn validate(self) -> Result<Self, ArtifactError> {
        if self.max_journals == 0
            || self.max_rows == 0
            || self.max_postings_per_journal == 0
            || self.batch_rows == 0
            || self.max_encoded_bytes_per_journal == 0
            || self.max_batch_bytes == 0
            || self.max_file_bytes == 0
            || self.max_postings_per_journal > self.batch_rows
            || self.max_encoded_bytes_per_journal > self.max_batch_bytes
            || u64::try_from(self.max_batch_bytes).map_or(true, |bytes| bytes > self.max_file_bytes)
        {
            return Err(ArtifactError::InvalidLimits);
        }
        Ok(self)
    }
}
