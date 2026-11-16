#![doc = "Decoding of stored journal rows and keyed lookup of stored journals."]

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::artifact::ArtifactError;
use clams_journal::{JournalEnvelope, JournalKind, JournalOrigin};
use clams_ledger::{
    AccountId, Amount, AssetId, ConnectionId, DateTime, Decimal, EntrySide, Instrument,
    InstrumentKind, JournalGroup, JournalId, LineId, Posting, PostingRole, Utc, Uuid,
};
use rusqlite::{Connection, params_from_iter};

#[doc = "The most journal keys bound in one statement, below SQLite's default variable limit."]
pub(super) const SQLITE_VARIABLE_CHUNK: usize = 900;

mod lookup;
pub(crate) use lookup::get_many_envelopes;
mod decode;
pub(crate) use decode::decode_posting;
use decode::{adapter, decode_kind, decode_origin, decode_timestamp};
