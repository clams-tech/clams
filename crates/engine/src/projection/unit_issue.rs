#![doc = "Builds the stored issue of a unit under its stable key."]

use bitcoin::hex::DisplayHex as _;
use clams_journal::artifact::UnitIssue;
use clams_ledger::ConnectionId;

#[doc = r" The issue `code` of the unit `(unit_kind, unit_key)` that `connection` reports with `detail`, the"]
#[doc = r" `ordinal`-th of its code in that unit (0 for the only one)."]
#[doc = r""]
#[doc = r" The key is `{code}:{unit_kind}:{hex(unit_key)}:{connection or -}:{ordinal}`. It does not depend on"]
#[doc = r" the detail, so the same finding keeps its key when its detail changes. The caller gives the issues"]
#[doc = r" of one code in one unit consecutive ordinals in the order it raises them."]
pub(super) fn unit_issue(
    code: i64,
    unit_kind: i64,
    unit_key: Vec<u8>,
    connection: Option<ConnectionId>,
    ordinal: u32,
    detail: Vec<u8>,
) -> UnitIssue {
    let issue_key = format!(
        "{code}:{unit_kind}:{}:{}:{ordinal}",
        unit_key.to_lower_hex_string(),
        connection.map_or_else(|| "-".to_owned(), |id| id.to_string()),
    );
    UnitIssue {
        event_id: None,
        issue_key,
        code,
        unit_kind,
        unit_key,
        connection_id: connection,
        detail,
    }
}

