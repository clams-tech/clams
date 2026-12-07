#![doc = "`ProjectionError`: archive, artifact, storage, report and durable CSV failures."]

use super::{
    ArtifactError, CsvError, Error, OfflineDecodeError, PathBuf, ReportError, StorageError, io,
};

#[doc = "Why a report needs a newly processed journal generation."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum JournalGenerationError {
    #[doc = "The book has never published journals."]
    #[error("there is no active journal generation; process journals to publish one")]
    Missing,
    #[doc = "Changes since the last publication affect accounting."]
    #[error(
        "active journal generation is stale; run `clams journals process` to refresh it, or pass --allow-stale"
    )]
    Stale,
}

#[doc = r" Archive, artifact, storage, report, or durable CSV failure."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum ProjectionError {
    #[doc = "The book needs journal processing before it can serve reports."]
    #[error("{0}")]
    Generation(#[source] JournalGenerationError),
    #[doc = r" Journal staging or finalization failed."]
    #[error(transparent)]
    Artifact(#[from] ArtifactError),
    #[doc = r" Request identities or coverage evidence disagreed."]
    #[error("invalid projection request: {0}")]
    InvalidRequest(&'static str),
    #[doc = r" Request identities or coverage evidence disagreed; the underlying failure is retained."]
    #[error("invalid projection request: {reason}")]
    InvalidRequestCause {
        #[doc = r" What was invalid."]
        reason: &'static str,
        #[doc = r" Underlying failure."]
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[doc = r" Cancellation was observed before storage publication."]
    #[error("projection cancelled before publication")]
    Cancelled {
        #[doc = r" Staged journals file, when cancellation followed writing."]
        artifact: Option<PathBuf>,
    },
    #[doc = r" Manifest/coverage staging bytes could not be encoded."]
    #[error("could not encode projection publication metadata")]
    Json(#[from] serde_json::Error),
    #[doc = r" A repeatable archived-source read failed before journal publication."]
    #[error("archived source snapshot read failed")]
    SourceStorage(#[source] StorageError),
    #[doc = r" No native Bitcoin asset is registered for the replayed source network."]
    #[error(transparent)]
    UnregisteredAsset(#[from] crate::connections::UnregisteredBitcoinAsset),
    #[doc = r" Standard chart and account-rule composition failed."]
    #[error(transparent)]
    StandardRules(#[from] clams_core::StandardRulesError),
    #[doc = r" Current retained source bytes could not be decoded or journalized."]
    #[error(transparent)]
    OfflineDecode(#[from] OfflineDecodeError),
    #[doc = r" Whole-journal report projection failed."]
    #[error(transparent)]
    Report(#[from] ReportError),
    #[doc = r" Incremental CSV encoding failed."]
    #[error(transparent)]
    Csv(#[from] CsvError),
    #[doc = r" Durable artifact/CSV filesystem operation failed."]
    #[error("failed to {action} at {path}: {source}")]
    Io {
        #[doc = r" Operation being attempted."]
        action: &'static str,
        #[doc = r" Relevant path."]
        path: PathBuf,
        #[doc = r" Underlying failure."]
        #[source]
        source: io::Error,
    },
    #[doc = r" The wrapped failure, with the underlying cause kept for the error source chain."]
    #[error("{error}")]
    Caused {
        #[doc = r" The classified failure."]
        error: Box<Self>,
        #[doc = r" The lower-level failure which produced it."]
        #[source]
        source: crate::cause::CauseSource,
    },
}

impl crate::cause::Caused for ProjectionError {
    fn caused(error: Box<Self>, source: crate::cause::CauseSource) -> Self {
        Self::Caused { error, source }
    }

    fn wrapped(&self) -> Option<&Self> {
        match self {
            Self::Caused { error, .. } => Some(error),
            Self::Generation(_)
            | Self::Artifact(_)
            | Self::InvalidRequest(_)
            | Self::InvalidRequestCause { .. }
            | Self::Cancelled { .. }
            | Self::Json(_)
            | Self::SourceStorage(_)
            | Self::UnregisteredAsset(_)
            | Self::StandardRules(_)
            | Self::OfflineDecode(_)
            | Self::Report(_)
            | Self::Csv(_)
            | Self::Io { .. } => None,
        }
    }
}

impl ProjectionError {
    #[doc = r" Wraps a failure as an invalid request that keeps it as the source."]
    pub(crate) fn invalid_because<E>(reason: &'static str) -> impl FnOnce(E) -> Self
    where
        E: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        move |source| Self::InvalidRequestCause {
            reason,
            source: source.into(),
        }
    }
}
