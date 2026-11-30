#![doc = "Normalization of native node records into typed source facts."]
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    BitcoinNetwork, CanonicalEntityId, DatasetKind, EntityKind, EntityStatus, ExactAmount,
    IdentityError, NormalizationContext, SourceOrdering, SourceProtocol, SourceRecordId,
    SourceVersion, Timestamp, TimestampError,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use clams_ledger::{Amount, AmountError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

mod channel;
mod cln;
mod decode;
mod encoding;
mod entity_ids;
mod errors;
mod fields;
mod htlcs;
mod identify;
mod lightning_facts;
mod lnd;
mod lnd_attempt_profiles;
mod lnd_attempts;
mod lnd_channel_identity;
#[cfg(feature = "lnd-grpc")]
mod lnd_grpc_forward;
#[cfg(feature = "lnd-grpc")]
mod lnd_grpc_invoice;
#[cfg(feature = "lnd-grpc")]
mod lnd_grpc_payment;
#[cfg(feature = "lnd-grpc")]
mod lnd_grpc_review;
mod lnd_payment;
mod lnd_payment_state;
mod nwc_archive;
mod nwc_eligibility;
mod nwc_payment;
mod onchain_facts;
mod timestamps;
mod transaction;

use channel::decode_channel;
use cln::{decode_cln_forward, decode_cln_invoice, decode_cln_payment};
#[cfg(feature = "lnd-grpc")]
use decode::validate_decoder_version;
pub use decode::{decode_record, decode_record_versioned};
use encoding::{
    check_decoded_cardinality, decoder_description, encode_component, enforce_limit, hex, invalid,
    invalid_caused, json_object, parse_hash,
};
pub use entity_ids::{canonical_entity_id, onchain_transaction_id};
pub use errors::NormalizeError;
use fields::{
    hash_field, msat_field, optional_hash_field, optional_msat_field, optional_text, optional_u64,
    status, text_field, text_or_integer_field, u64_field,
};
use htlcs::{decode_lnd_invoice_htlcs, optional_u32};
use identify::cln_invoice_source_id;
pub use identify::identify_source_record;
pub use lightning_facts::{
    ForwardFact, InvoiceFact, InvoiceHtlcFact, InvoiceSettlementRail, ObservedPaymentPartFact,
    PaymentAttemptFact, PaymentFact, SourceLimits,
};
use lnd::{decode_lnd_forward, decode_lnd_invoice, lnd_forward_identity};
#[cfg(feature = "lnd-grpc")]
use lnd_attempt_profiles::final_hop_profile;
use lnd_attempt_profiles::{FinalHopEvidence, final_hop_evidence};
#[cfg(feature = "lnd-grpc")]
use lnd_attempts::{
    ActiveAttemptCounts, DecodedPaymentRoute, resolved_time_core, route_semantics,
    validate_attempt_preimage_bytes,
};
use lnd_attempts::{
    DecodedAttempt, NativeAttemptProfile, NativeAttemptStatus, decode_lnd_payment_attempts,
    native_msat, native_u64, optional_nanos,
};
pub use lnd_channel_identity::{LndChannelIdentity, LndChannelIdentityError, identify_lnd_channel};
#[cfg(feature = "lnd-grpc")]
pub use lnd_grpc_forward::decode_lnd_grpc_forward_record;
#[cfg(feature = "lnd-grpc")]
pub use lnd_grpc_invoice::decode_lnd_grpc_invoice_record;
#[cfg(feature = "lnd-grpc")]
pub use lnd_grpc_payment::decode_lnd_grpc_payment_record;
#[cfg(feature = "lnd-grpc")]
pub use lnd_grpc_review::decode_lnd_grpc_channel_funding_outpoint;
use lnd_payment::decode_lnd_payment;
#[cfg(feature = "lnd-grpc")]
use lnd_payment::validate_lnd_payment_attempts;
#[cfg(feature = "lnd-grpc")]
use lnd_payment_state::NativePaymentStatus;
use lnd_payment_state::{
    authoritative_payment_profile, completion_time, entity_status, native_hex_32, payment_status,
    successful_count, validate_mpp, validated_amp_preimage, validated_preimage,
};
pub use nwc_archive::{
    NwcListRecord, decode_list_records as decode_nwc_list_records,
    decode_stored_record as decode_nwc_stored_record,
};
use nwc_eligibility::eligibility;
pub use nwc_eligibility::{
    MAX_MONEY_MSAT, NwcPaymentDirection, NwcPaymentEligibility, NwcPaymentIssue, NwcPaymentState,
    NwcPaymentType,
};
pub use nwc_payment::NwcPaymentFact;
pub use onchain_facts::{
    ChannelFact, DecodedFact, DecodedRecord, OnchainInputFact, OnchainOutpointFact,
    OnchainOutputFact, OnchainTransactionFact,
};
use timestamps::{optional_timestamp, timestamp_field, timestamp_from_nanos};
use transaction::decode_transaction;
