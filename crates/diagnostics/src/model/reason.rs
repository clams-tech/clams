#![doc = r" Diagnostics reason enums for failures, collection and retention."]
use serde::{Deserialize, Serialize};

#[doc = r" A reason code that is safe to persist and display."]
#[doc = r""]
#[doc = r" Reasons are grouped by the capture concern that raises them. Every code is"]
#[doc = r" unique across groups, so artifacts and status output carry the bare code."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Reason {
    #[doc = r" Record admission and in-memory accounting losses."]
    Collection(CollectionReason),
    #[doc = r" Diagnostics-root retention and artifact budget decisions."]
    Retention(RetentionReason),
    #[doc = r" Safe-root and filesystem layout refusals."]
    Safety(SafetyReason),
    #[doc = r" Writer, sampler, child-process, and shutdown failures."]
    Process(ProcessReason),
    #[doc = r" Failures while inspecting persisted run artifacts."]
    Inspection(InspectionReason),
}

#[doc = r" Losses while admitting or accounting for diagnostic records."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectionReason {
    #[doc = r" The bounded record queue was full."]
    QueueFull,
    #[doc = r" A record exceeded its encoded size bound."]
    RecordTooLarge,
    #[doc = r" A record failed allowlist validation."]
    InvalidRecord,
    #[doc = r" A bounded counter would have overflowed."]
    CounterOverflow,
    #[doc = r" The open-span bound was reached."]
    SpanLimitReached,
    #[doc = r" The summary row bound was reached."]
    SummaryLimitReached,
    #[doc = r" The reason inventory bound was reached."]
    ReasonLimitReached,
}

impl CollectionReason {
    pub(crate) const ALL: [Self; 7] = [
        Self::QueueFull,
        Self::RecordTooLarge,
        Self::InvalidRecord,
        Self::CounterOverflow,
        Self::SpanLimitReached,
        Self::SummaryLimitReached,
        Self::ReasonLimitReached,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::QueueFull => "queue_full",
            Self::RecordTooLarge => "record_too_large",
            Self::InvalidRecord => "invalid_record",
            Self::CounterOverflow => "counter_overflow",
            Self::SpanLimitReached => "span_limit_reached",
            Self::SummaryLimitReached => "summary_limit_reached",
            Self::ReasonLimitReached => "reason_limit_reached",
        }
    }
}

#[doc = r" Retention and artifact budget decisions."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RetentionReason {
    #[doc = r" A run reached its artifact byte budget."]
    ArtifactLimitReached,
    #[doc = r" The diagnostics root reached its retention budget."]
    RetentionLimitReached,
    #[doc = r" Another process held the retention lock."]
    RetentionBusy,
}

impl RetentionReason {
    pub(crate) const ALL: [Self; 3] = [
        Self::ArtifactLimitReached,
        Self::RetentionLimitReached,
        Self::RetentionBusy,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::ArtifactLimitReached => "artifact_limit_reached",
            Self::RetentionLimitReached => "retention_limit_reached",
            Self::RetentionBusy => "retention_busy",
        }
    }
}

#[doc = r" Safe-root and filesystem layout refusals."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyReason {
    #[doc = r" The diagnostics layout was not safe to use."]
    UnsafeLayout,
    #[doc = r" The diagnostics root overlapped a selected data root."]
    SelectedDataRoot,
    #[doc = r" A selected data root could not be probed."]
    RootProbeFailed,
    #[doc = r" Too many selected data roots were supplied."]
    TooManySelectedRoots,
    #[doc = r" The diagnostics root contained a Clams data root."]
    ClamsRootFound,
}

impl SafetyReason {
    pub(crate) const ALL: [Self; 5] = [
        Self::UnsafeLayout,
        Self::SelectedDataRoot,
        Self::RootProbeFailed,
        Self::TooManySelectedRoots,
        Self::ClamsRootFound,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::UnsafeLayout => "unsafe_layout",
            Self::SelectedDataRoot => "selected_data_root",
            Self::RootProbeFailed => "root_probe_failed",
            Self::TooManySelectedRoots => "too_many_selected_roots",
            Self::ClamsRootFound => "clams_root_found",
        }
    }
}

#[doc = r" Writer, sampler, child-process, and shutdown failures."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessReason {
    #[doc = r" The writer thread could not be spawned."]
    WriterSpawnFailed,
    #[doc = r" The resource sampler failed."]
    ResourceSamplerFailed,
    #[doc = r" A signal could not be forwarded to the child process."]
    ChildSignalForwardFailed,
    #[doc = r" Waiting for the child process failed."]
    ChildWaitFailed,
    #[doc = r" The writer stopped unexpectedly."]
    WriterFailed,
    #[doc = r" An artifact write failed."]
    WriteFailed,
    #[doc = r" An artifact flush failed."]
    FlushFailed,
    #[doc = r" Shutdown exceeded its bounded wait."]
    ShutdownTimedOut,
    #[doc = r" A span was still open at shutdown."]
    OpenSpanAtShutdown,
}

impl ProcessReason {
    pub(crate) const ALL: [Self; 9] = [
        Self::WriterSpawnFailed,
        Self::ResourceSamplerFailed,
        Self::ChildSignalForwardFailed,
        Self::ChildWaitFailed,
        Self::WriterFailed,
        Self::WriteFailed,
        Self::FlushFailed,
        Self::ShutdownTimedOut,
        Self::OpenSpanAtShutdown,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::WriterSpawnFailed => "writer_spawn_failed",
            Self::ResourceSamplerFailed => "resource_sampler_failed",
            Self::ChildSignalForwardFailed => "child_signal_forward_failed",
            Self::ChildWaitFailed => "child_wait_failed",
            Self::WriterFailed => "writer_failed",
            Self::WriteFailed => "write_failed",
            Self::FlushFailed => "flush_failed",
            Self::ShutdownTimedOut => "shutdown_timed_out",
            Self::OpenSpanAtShutdown => "open_span_at_shutdown",
        }
    }
}

#[doc = r" Failures while inspecting persisted run artifacts."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionReason {
    #[doc = r" The run manifest was absent."]
    ManifestMissing,
    #[doc = r" The run manifest could not be read."]
    ManifestReadFailed,
    #[doc = r" The run manifest was malformed or unsafe."]
    ManifestInvalid,
    #[doc = r" The run summary was absent."]
    SummaryMissing,
    #[doc = r" The run summary could not be read."]
    SummaryReadFailed,
    #[doc = r" The run summary was malformed or unsafe."]
    SummaryInvalid,
}

impl InspectionReason {
    pub(crate) const ALL: [Self; 6] = [
        Self::ManifestMissing,
        Self::ManifestReadFailed,
        Self::ManifestInvalid,
        Self::SummaryMissing,
        Self::SummaryReadFailed,
        Self::SummaryInvalid,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::ManifestMissing => "manifest_missing",
            Self::ManifestReadFailed => "manifest_read_failed",
            Self::ManifestInvalid => "manifest_invalid",
            Self::SummaryMissing => "summary_missing",
            Self::SummaryReadFailed => "summary_read_failed",
            Self::SummaryInvalid => "summary_invalid",
        }
    }
}

impl Reason {
    pub(crate) const COUNT: usize = CollectionReason::ALL.len()
        + RetentionReason::ALL.len()
        + SafetyReason::ALL.len()
        + ProcessReason::ALL.len()
        + InspectionReason::ALL.len();

    pub(crate) fn all() -> impl Iterator<Item = Self> {
        CollectionReason::ALL
            .into_iter()
            .map(Self::Collection)
            .chain(RetentionReason::ALL.into_iter().map(Self::Retention))
            .chain(SafetyReason::ALL.into_iter().map(Self::Safety))
            .chain(ProcessReason::ALL.into_iter().map(Self::Process))
            .chain(InspectionReason::ALL.into_iter().map(Self::Inspection))
    }

    #[doc = r" Returns the stable safe label used in status output."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Collection(reason) => reason.as_str(),
            Self::Retention(reason) => reason.as_str(),
            Self::Safety(reason) => reason.as_str(),
            Self::Process(reason) => reason.as_str(),
            Self::Inspection(reason) => reason.as_str(),
        }
    }
}

const _: () = assert!(
    Reason::COUNT <= 64,
    "reason inventory must fit the atomic 64-bit loss map"
);
