#![doc = "Bounded decoders that turn retained provider records (LND gRPC and REST, Core Lightning REST, Phoenix and Phoenixd, River and Custom statements, NWC, Liquid Esplora and Electrum) into typed source facts. Decoding keeps unknown fields as evidence and establishes no ownership or accounting meaning. The `lnd-grpc` feature adds the protobuf decoders; the default feature set keeps that dependency graph out."]

pub mod bitcoin_rpc;
mod bytes32;
mod cause;
pub mod cln_commando;
pub mod cln_rest;
pub mod closing;
pub mod csv_mapping;
mod csv_statement;
pub mod custom;
pub mod electrum;
pub mod esplora;
mod esplora_json;
pub mod funding;
pub mod hex_json;
mod host_endpoint;
mod identity;
mod json_fault;
pub mod lightning_csv;
mod lightning_invoice;
#[cfg(feature = "liquid")]
mod liquid_consensus;
#[cfg(feature = "liquid")]
pub mod liquid_electrum;
#[cfg(feature = "liquid")]
pub mod liquid_esplora;
pub mod liquid_policy;
#[cfg(feature = "lnd-grpc")]
pub mod lnd_grpc;
#[cfg(feature = "lnd-grpc")]
mod lnd_grpc_identity;
pub mod lnd_rest;
mod model;
pub mod movements;
mod native_json;
mod normalize;
pub mod nwc;
pub mod nwc_receipt_policy;
pub mod phoenix;
pub mod phoenixd_native;
pub mod proxy;
mod raw_records;
mod rfc3339;
pub mod river;
pub mod routing;
mod script_hash;
pub mod settlement_datasets;
mod spent_output;
pub mod transactions;

pub use bitcoin;
#[cfg(feature = "liquid")]
pub use elements;

#[doc = r" The sole supported source decoder contract for this unreleased baseline."]
pub const CURRENT_DECODER_VERSION: u32 = 1;

pub use cause::{Cause, JsonErrorKind};
pub use identity::{
    CanonicalEntityId, CanonicalEntityIdTag, EventId, EventIdTag, IdentityError, ObservationKey,
    ParticipantId, ParticipantIdTag, SourceRecordId, SourceRecordIdTag, TextId, TextIdTag,
};
pub use json_fault::JsonFault;
pub use lightning_invoice::{is_raw_lightning_invoice, raw_lightning_invoice_sql_exclusion};
pub use model::{
    AttributionRole, BitcoinNetwork, DatasetKind, EntityKind, EntityStatus, ExactAmount,
    NormalizationContext, NormalizationVersion, OriginalPayload, RecordEncoding, SourceOrdering,
    SourceProtocol, SourceVersion, Timestamp, TimestampError,
};
pub use normalize::{
    ChannelFact, DecodedFact, DecodedRecord, ForwardFact, InvoiceFact, InvoiceHtlcFact,
    InvoiceSettlementRail, MAX_MONEY_MSAT, NormalizeError, NwcListRecord, NwcPaymentDirection,
    NwcPaymentEligibility, NwcPaymentFact, NwcPaymentIssue, NwcPaymentState, NwcPaymentType,
    ObservedPaymentPartFact, OnchainInputFact, OnchainOutpointFact, OnchainOutputFact,
    OnchainTransactionFact, PaymentAttemptFact, PaymentFact, SourceLimits, canonical_entity_id,
    decode_nwc_list_records, decode_nwc_stored_record, decode_record, decode_record_versioned,
    identify_source_record, onchain_transaction_id,
};
pub use spent_output::SpentOutput;

#[cfg(feature = "lnd-grpc")]
pub use normalize::decode_lnd_grpc_channel_funding_outpoint;
