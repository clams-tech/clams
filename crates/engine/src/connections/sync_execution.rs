#![doc = "The wall-time deadline, cancellation token, selected source and loaded plugins of one connection-sync invocation."]

use std::time::Instant;

use crate::CancellationToken;
use crate::plugins::InstalledPlugins;
use clams_ledger::ConnectionId;
use serde::Serialize;
use thiserror::Error;

#[doc = "Why an invocation stopped before every source finished."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStop {
    #[doc = "The caller's shared cancellation token is cancelled."]
    Cancelled,
    #[doc = "The caller's absolute invocation deadline has arrived."]
    Deadline,
}

impl SyncStop {
    #[doc = "Returns the stable snake-case label of this stop reason."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::Deadline => "deadline",
        }
    }
}

#[doc = "An error while admitting a provider request for the selected source."]
#[non_exhaustive]
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum SyncAdmissionError {
    #[doc = "Cancellation or the deadline stopped this admission."]
    #[error("sync admission stopped: {}", .0.as_str())]
    Stopped(SyncStop),
    #[doc = "A request requires a source selected with `begin_source`."]
    #[error("no current sync source has been selected")]
    NoCurrentSource,
    #[doc = "The owning operation requested a source other than the selected identity."]
    #[error("sync selected connection {selected}, but the operation requested {requested}")]
    WrongSource {
        #[doc = "Connection identity currently selected by the invocation."]
        selected: ConnectionId,
        #[doc = "Connection identity required by the owning operation."]
        requested: ConnectionId,
    },
}

#[doc = "One invocation's absolute deadline, cancellation token, currently selected source and the"]
#[doc = "installed plugins its plugin connections sync through, each compiled at most once per invocation."]
#[non_exhaustive]
pub struct SyncExecution<'a> {
    deadline: Instant,
    cancellation: &'a CancellationToken,
    current_source: Option<ConnectionId>,
    plugins: Option<InstalledPlugins>,
}

impl<'a> SyncExecution<'a> {
    #[doc = "Starts an invocation with one caller-owned deadline and cancellation token."]
    #[must_use]
    pub const fn new(deadline: Instant, cancellation: &'a CancellationToken) -> Self {
        Self {
            deadline,
            cancellation,
            current_source: None,
            plugins: None,
        }
    }

    #[doc = "Lets this invocation sync plugin connections through the plugins `plugins` holds. Without it a"]
    #[doc = "plugin connection fails as not installed."]
    #[must_use]
    pub fn with_plugins(mut self, plugins: InstalledPlugins) -> Self {
        self.plugins = Some(plugins);
        self
    }

    #[doc = "The installed plugins of this invocation, shared by every plugin connection it syncs."]
    pub(crate) const fn plugins_mut(&mut self) -> Option<&mut InstalledPlugins> {
        self.plugins.as_mut()
    }

    #[doc = "Returns the absolute deadline shared by every source."]
    #[must_use]
    pub const fn deadline(&self) -> Instant {
        self.deadline
    }

    #[doc = "Returns the invocation's caller-owned cancellation token."]
    #[must_use]
    pub const fn cancellation_token(&self) -> &'a CancellationToken {
        self.cancellation
    }

    #[doc = "Selects the source the following requests belong to."]
    pub const fn begin_source(&mut self, id: ConnectionId) {
        self.current_source = Some(id);
    }

    #[doc = "Returns the most recently selected source identity."]
    #[must_use]
    pub const fn current_source(&self) -> Option<ConnectionId> {
        self.current_source
    }

    #[doc = "Verifies that an owning operation matches the selected source.\n\n# Errors\n\nReturns [`SyncAdmissionError::NoCurrentSource`] when no source was selected, or [`SyncAdmissionError::WrongSource`] for another connection identity."]
    pub fn require_source(&self, requested: ConnectionId) -> Result<(), SyncAdmissionError> {
        let selected = self
            .current_source
            .ok_or(SyncAdmissionError::NoCurrentSource)?;
        if selected != requested {
            return Err(SyncAdmissionError::WrongSource {
                selected,
                requested,
            });
        }
        Ok(())
    }

    #[doc = "Observes cancellation or expiry of the deadline; cancellation takes precedence."]
    #[must_use]
    pub fn time_stop(&self, now: Instant) -> Option<SyncStop> {
        if self.cancellation.is_cancelled() {
            Some(SyncStop::Cancelled)
        } else if now >= self.deadline {
            Some(SyncStop::Deadline)
        } else {
            None
        }
    }

    #[doc = "Admits one provider request for the selected source.\n\n# Errors\n\nReturns [`SyncAdmissionError::Stopped`] after cancellation or the deadline, or the error of a missing selected source."]
    pub fn admit(&self, now: Instant) -> Result<(), SyncAdmissionError> {
        if let Some(stop) = self.time_stop(now) {
            return Err(SyncAdmissionError::Stopped(stop));
        }
        self.current_source
            .map(|_| ())
            .ok_or(SyncAdmissionError::NoCurrentSource)
    }
}
