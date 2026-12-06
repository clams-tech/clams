#![doc = "Transaction-independent exchange-rate planning, strict parsing, and bounded fetch."]
#![doc = ""]
#![doc = "Pure decisions (`plan`, `lookup`, the parsers, the domain types) take explicit inputs and"]
#![doc = "perform no I/O. [`Client`] and [`sync`] are the effectful adapter and orchestration, and"]
#![doc = "persistence is the [`RateStore`] trait implemented elsewhere."]

mod batch;
mod csv;
mod daily;
mod endpoint;
mod error;
mod http;
mod lookup;
mod pair;
mod plan;
mod rate;
mod sync;
mod time;


pub use batch::{BatchKind, RateBatch, RateStore};
pub use clams_ledger::CancellationToken;
pub use csv::{MAX_ARCHIVE_ROWS, parse_archive, parse_current, parse_recent, render_rates};
pub use daily::{DailyAverage, daily_averages};
pub use endpoint::{CLAMS_RATES_ROOT, EndpointError, Endpoints};
pub use error::{ModelError, ParseError, RowError};
pub use http::{Client, FetchError, FetchResult, Limits};
pub use lookup::{Lookup, lookup};
pub use pair::{CurrencyPair, FiatCode, SUPPORTED_FIAT_CODES};
pub use plan::{
    ArchiveRequest, CurrentRequest, MAX_RECENT_RATES, PairState, Plan, RecentRequest, Request, plan,
};
pub use rate::{Granularity, Rate, Source, parse_price};
pub use sync::{Outcome, SyncError, SyncReport, sync};
pub use time::UtcHour;
