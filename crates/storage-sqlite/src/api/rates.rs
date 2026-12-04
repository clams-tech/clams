#![doc = r" Durable exchange-rate series and coverage, independent of accounting data."]
#![doc = r""]
#![doc = r" Rates are public market data fetched for tracked reporting pairs. Persisting them never"]
#![doc = r" changes the root data revision or journal generations, so reports"]
#![doc = r" built before a rate sync remain valid and a later report simply finds more rates."]

mod record;

pub use record::{
    ExchangeRateRecord, MAX_RATE_BATCH_ROWS, MAX_RATE_ETAG_BYTES, MAX_RATE_PRICE_SCALE,
    MAX_RATE_SOURCE_BYTES, RateBatchKindRecord, RateBatchRecord, RateCoverageRecord,
    RateGranularityRecord, RatePersistReceipt, RateSourceRecord, validate_rate_etag,
    validate_rate_pair,
};
