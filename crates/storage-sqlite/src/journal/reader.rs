#![doc = "Decoding of stored journal rows and keyed lookup of stored journals."]

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::artifact::ArtifactError;
use clams_journal::{JournalEnvelope, JournalKind, JournalOrigin};
use clams_ledger::{
    AccountId, Amount, AssetId, ConnectionId, Decimal, EntrySide, Instrument, InstrumentKind,
    JournalGroup, JournalId, LineId, Posting, PostingRole, Timestamp,
};
use rusqlite::{Connection, params_from_iter};

use crate::codec::{SQLITE_VARIABLE_CHUNK, in_list_bucket, pad_in_list, placeholders};

mod lookup;
pub(crate) use lookup::{get_many_envelopes, load_postings_by_keys};
mod decode;
pub(crate) use decode::decode_posting;
use decode::{adapter, decode_kind, decode_origin, decode_timestamp};
