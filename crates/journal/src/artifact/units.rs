#![doc = "Dirty units, source context and issue summaries of a journal artifact read."]
#[doc = r" The units of source facts whose journals a publication replaces; every other stored"]
#[doc = r" journal is kept as it is."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirtyUnits {
    #[doc = r" Dirty units by `(unit kind, unit key)`."]
    pub units: std::collections::BTreeSet<(i64, Vec<u8>)>,
    #[doc = r" Networks whose every on-chain unit is dirty."]
    pub networks: std::collections::BTreeSet<String>,
}

#[doc = r" What one connection contributed to a build beyond its archive rows: the Bitcoin network it"]
#[doc = r" is an eligible owned wallet or node on, and whether its scan was included."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceContext {
    #[doc = r" The connection."]
    pub connection_id: clams_ledger::ConnectionId,
    #[doc = r" The network of an eligible owned Bitcoin wallet or node; `None` for other connections."]
    pub network: Option<String>,
    #[doc = r" Whether the connection's archive scan took part in the on-chain build."]
    pub included: bool,
}

#[doc = r" An accounting unknown raised by one unit of source facts, with the typed reason the"]
#[doc = r" operator reads."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitIssue {
    #[doc = r" Stable identity: the same unknown in the same unit has the same key in every build."]
    pub issue_key: String,
    #[doc = "Source event identity when the retained unit identifies one event."]
    pub event_id: Option<String>,
    #[doc = r" Issue code owned by the storage adapter."]
    pub code: i64,
    #[doc = r" Kind of the unit the issue belongs to."]
    pub unit_kind: i64,
    #[doc = r" Identity of the unit within its kind."]
    pub unit_key: Vec<u8>,
    #[doc = r" The connection whose records raised the issue, when one did."]
    pub connection_id: Option<clams_ledger::ConnectionId>,
    #[doc = r" Encoded reason."]
    pub detail: Vec<u8>,
}

#[doc = r" Counts returned after a complete bounded generation read."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtifactReadSummary {
    #[doc = r" Number of validated whole journals visited."]
    pub journal_count: u64,
    #[doc = r" Number of posting rows decoded."]
    pub row_count: u64,
}
