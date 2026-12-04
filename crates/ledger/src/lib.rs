#![doc = "Pure accounting foundation: exact amounts, validated journal groups, balance projections, caller-supplied source coverage and half-open UTC time ranges. `JournalGroup::try_new` checks the accounting invariants and returns a validated group or a typed error. The caller supplies every external fact (identifiers, timestamps, accounts, assets, wallet attribution); the crate reads no wallets, looks up no rates and performs no I/O."]

mod amount;
pub mod balances;
mod cancellation;
mod counters;
mod coverage;
mod currency;
mod decimal;
mod exact_ratio;
mod ids;
mod instrument;
mod journal;
mod rate_source;
mod time_range;
mod timestamp;
mod zone;

pub use amount::{Amount, AmountError, MAX_PRECISION, MSATS_PER_SAT, sats_to_msats};
pub use cancellation::CancellationToken;
pub use counters::{Generation, MAX_DURABLE_COUNTER, Revision};
pub use coverage::{
    CoverageError, InputCoverage, MAX_ISSUE_TEXT_BYTES, ReportCoverage, ReportIssue,
    ReportIssueKind, ReportIssueSummary, ReportStatus,
};
pub use currency::is_fiat_currency_code;
pub use decimal::Decimal;
pub use exact_ratio::{ExactRatio, RatioError};
pub use ids::{
    AccountId, AccountIdTag, AssetId, AssetIdTag, ConnectionId, ConnectionIdTag, IdError,
    JournalId, JournalIdError, LineId, OnchainSourceId, OnchainSourceIdTag, PostingId, UuidId,
    UuidIdTag, UuidParseError,
};
pub use instrument::{Instrument, InstrumentError, InstrumentKind, MAX_INSTRUMENT_KEY_BYTES};
pub use journal::{
    AssetTotals, EntrySide, JournalError, JournalGroup, Posting, PostingRole, sort_groups,
};
pub use rate_source::{MAX_RATE_SOURCE_BYTES, RateSource, RateSourceError};
pub use time_range::{TimeRange, TimeRangeError};
pub use timestamp::{LocalDate, Timestamp, TimestampParseError};
pub use zone::{MidnightResolution, Zone, ZoneError};
