#![doc = r" Conflict kinds reported by storage writes."]

#[doc = r" The durable expectation which failed, grouped by the state family that changed."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConflictKind {
    #[doc = r" Managed transfers."]
    Projection(ProjectionConflict),
    #[doc = r" Book settings optimistic revision."]
    SettingRevision,
}

impl ConflictKind {
    #[doc = r" Stable variant name used in error messages."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Projection(kind) => kind.as_str(),
            Self::SettingRevision => "SettingRevision",
        }
    }
}

#[doc = r" Managed transfers."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionConflict {
    #[doc = r" Managed transfer source or link state changed."]
    TransferRevision,
}

impl ProjectionConflict {
    #[doc = r" Stable variant name used in error messages."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TransferRevision => "TransferRevision",
        }
    }
}
