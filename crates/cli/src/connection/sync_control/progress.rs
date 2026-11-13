#![doc = r" Mapping of sync progress to diagnostic outcomes."]
use crate::storage::DiagnosticOutcome;
use clams_engine::connections::SyncStop;

#[doc = r" Where one sync invocation ended, as reported in the `progress` output field."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::connection) enum SyncProgress {
    #[doc = r" The sync advanced and stopped before the traversal finished."]
    Advanced,
    #[doc = r" The invocation observed cancellation."]
    Cancelled,
    #[doc = r" A wallet scan satisfied its discovery target."]
    Completed,
    #[doc = r" The wall-time bound ended the invocation."]
    Limited,
    #[doc = r" Phoenixd needs network access for the next step."]
    NetworkRequired,
    #[doc = r" The wall-time bound or a stop request ended a started run."]
    Stopped,
    #[doc = r" The wall-time bound or a stop request ended the invocation before any request."]
    StoppedBeforeStart,
    #[doc = r" The provider's bounded current view was fully traversed."]
    TraversedPartial,
}

impl SyncProgress {
    #[doc = r" The stable output label."]
    pub(in crate::connection) const fn as_str(self) -> &'static str {
        match self {
            Self::Advanced => "advanced",
            Self::Cancelled => "cancelled",
            Self::Completed => "completed",
            Self::Limited => "limited",
            Self::NetworkRequired => "network_required",
            Self::Stopped => "stopped",
            Self::StoppedBeforeStart => "stopped_before_start",
            Self::TraversedPartial => "traversed_partial",
        }
    }
    pub(super) fn diagnostic_outcome(self, stop: Option<SyncStop>) -> DiagnosticOutcome {
        if stop == Some(SyncStop::Cancelled) || self == Self::Cancelled {
            return DiagnosticOutcome::Cancelled;
        }
        if self == Self::Completed && stop.is_none() {
            return DiagnosticOutcome::Succeeded;
        }
        DiagnosticOutcome::Partial
    }
}

