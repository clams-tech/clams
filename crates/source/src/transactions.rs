#![doc = r" Bounded offline decoding of retained native Bitcoin transaction objects."]
use crate::Cause;
use bitcoin::{BlockHash, OutPoint, Transaction};
pub(crate) mod decode;
#[cfg(feature = "lnd-grpc")]
mod grpc;
pub use decode::{decode_native_transaction, decode_native_transaction_identity};
#[cfg(feature = "lnd-grpc")]
pub use grpc::decode_lnd_grpc_native_transaction;

#[doc = r" Native object schema, independent of source labels or accounting purpose."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTransactionKind {
    #[doc = r" One `listtransactions.transactions[]` object."]
    ClnListTransactions,
    #[doc = r" One LND `GetTransactions` object, REST JSON or gRPC protobuf."]
    LndGetTransactions,
}
#[doc = r" Resource bounds checked before retained-row and consensus decoding."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeTransactionLimits {
    #[doc = r" Maximum bytes in one retained native row (JSON or protobuf)."]
    pub max_payload_bytes: usize,
    #[doc = r" Maximum decoded consensus transaction bytes."]
    pub max_transaction_bytes: usize,
}
#[doc = r" Source observations only: these never establish active-chain membership."]
#[doc = r" Explicit zero and negative native values are preserved independently of absence."]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NativeTransactionObservation {
    #[doc = r" CLN unsigned height or LND signed height, including unconfirmed sentinels."]
    pub block_height: Option<i64>,
    #[doc = r" LND block hash; omitted or empty protobuf string means no hash assertion."]
    pub block_hash: Option<BlockHash>,
    #[doc = r" LND reported confirmation count."]
    pub confirmations: Option<i32>,
    #[doc = r" LND transaction timestamp in seconds, not necessarily block time."]
    pub timestamp_seconds: Option<i64>,
    #[doc = r" CLN position within the observed block."]
    pub transaction_index: Option<u32>,
}
#[doc = r" Validated transaction plus partial native observations. The caller retains"]
#[doc = r" original payload bytes."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeTransactionRecord {
    kind: NativeTransactionKind,
    transaction: Transaction,
    raw_transaction: Vec<u8>,
    observed: NativeTransactionObservation,
    output_ownership: Vec<NativeOutputOwnership>,
    amount_sat: Option<i64>,
    previous_outpoints: Vec<NativePreviousOutPoint>,
}

#[doc = r" One LND-reported input ownership flag paired with its exact consensus input."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativePreviousOutPoint {
    input_index: u32,
    outpoint: OutPoint,
    reported_outpoint: Option<OutPoint>,
    is_our_output: Option<bool>,
}

impl NativePreviousOutPoint {
    #[doc = r" Position in the consensus input vector and native previous-outpoint list."]
    #[must_use]
    pub const fn input_index(self) -> u32 {
        self.input_index
    }
    #[doc = r" Exact consensus input outpoint, validated against any native assertion."]
    #[must_use]
    pub const fn outpoint(self) -> OutPoint {
        self.outpoint
    }
    #[doc = r" Exact outpoint present in the retained LND row, absent if JSON omitted it."]
    #[must_use]
    pub const fn reported_outpoint(self) -> Option<OutPoint> {
        self.reported_outpoint
    }
    #[doc = r" Decoded proto3 boolean. On a present row, an omitted wire/JSON scalar is"]
    #[doc = r" its schema-defined default, false; no rows means the array was absent."]
    #[must_use]
    pub const fn is_our_output(self) -> Option<bool> {
        self.is_our_output
    }
}

#[doc = r" Presence-aware LND wallet ownership assertion for one consensus output."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeOutputOwnership {
    output_index: u32,
    is_our_address: Option<bool>,
}

impl NativeOutputOwnership {
    #[doc = r" Consensus output position."]
    #[must_use]
    pub const fn output_index(self) -> u32 {
        self.output_index
    }
    #[doc = r" Transport-relative ownership assertion. REST JSON absence and a missing"]
    #[doc = r" gRPC detail row stay unknown; a present protobuf row uses proto3 defaults."]
    #[must_use]
    pub const fn is_our_address(self) -> Option<bool> {
        self.is_our_address
    }
}

#[doc = r" Stable transaction identity proven from complete consensus bytes."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeTransactionIdentity {
    kind: NativeTransactionKind,
    transaction: Transaction,
    raw_transaction: Vec<u8>,
}

impl NativeTransactionIdentity {
    #[doc = r" Native schema used to decode identity."]
    #[must_use]
    pub const fn kind(&self) -> NativeTransactionKind {
        self.kind
    }
    #[doc = r" Complete consensus transaction, including witness bytes."]
    #[must_use]
    pub const fn transaction(&self) -> &Transaction {
        &self.transaction
    }
    #[doc = r" Exact consensus bytes decoded from the native raw transaction field."]
    #[must_use]
    pub fn raw_transaction_bytes(&self) -> &[u8] {
        &self.raw_transaction
    }
}
impl NativeTransactionRecord {
    #[doc = r" Builds the record of an LND wallet transaction from archived facts: its consensus"]
    #[doc = r" transaction and bytes, the source's confirmation answers and, per output and per"]
    #[doc = r" input, the node's ownership answer when it gave one."]
    #[must_use]
    pub fn from_archive(
        (transaction, raw_transaction): (Transaction, Vec<u8>),
        observed: NativeTransactionObservation,
        (outputs, inputs): (&[Option<bool>], &[Option<bool>]),
    ) -> Self {
        let output_ownership = outputs
            .iter()
            .zip(0_u32..)
            .map(|(answer, output_index)| NativeOutputOwnership {
                output_index,
                is_our_address: *answer,
            })
            .collect();
        let previous_outpoints = transaction
            .input
            .iter()
            .zip(inputs)
            .zip(0_u32..)
            .map(|((input, answer), input_index)| NativePreviousOutPoint {
                input_index,
                outpoint: input.previous_output,
                reported_outpoint: answer.is_some().then_some(input.previous_output),
                is_our_output: *answer,
            })
            .collect();
        Self {
            kind: NativeTransactionKind::LndGetTransactions,
            transaction,
            raw_transaction,
            observed,
            output_ownership,
            amount_sat: None,
            previous_outpoints,
        }
    }
    #[doc = r" Native object schema."]
    #[must_use]
    pub const fn kind(&self) -> NativeTransactionKind {
        self.kind
    }
    #[doc = r" Consensus transaction, preserving witness and script bytes."]
    #[must_use]
    pub const fn transaction(&self) -> &Transaction {
        &self.transaction
    }
    #[doc = r" Exact consensus bytes decoded from the native raw transaction field."]
    #[must_use]
    pub fn raw_transaction_bytes(&self) -> &[u8] {
        &self.raw_transaction
    }
    #[doc = r" Partial source-native confirmation and time observations."]
    #[must_use]
    pub const fn observed(&self) -> &NativeTransactionObservation {
        &self.observed
    }
    #[doc = r" Presence-aware native ownership assertions, one per consensus output."]
    #[must_use]
    pub fn output_ownership(&self) -> &[NativeOutputOwnership] {
        &self.output_ownership
    }
    #[doc = r" LND's signed transaction amount in satoshis, if present in the native row."]
    #[doc = r" This is a source observation, not an accounting amount or confirmation."]
    #[must_use]
    pub const fn amount_sat(&self) -> Option<i64> {
        self.amount_sat
    }
    #[doc = r" LND previous-outpoint rows paired by order with exact consensus inputs."]
    #[doc = r" An omitted native array stays empty. A present proto3 row with an"]
    #[doc = r" omitted `is_our_output` scalar carries the schema default `false`."]
    #[must_use]
    pub fn previous_outpoints(&self) -> &[NativePreviousOutPoint] {
        &self.previous_outpoints
    }
}
#[doc = r" Safe errors contain field names only, never transaction or payload contents."]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TransactionDecodeError {
    #[doc = r" JSON byte limit exceeded."]
    #[error("transaction payload exceeds byte limit")]
    PayloadTooLarge,
    #[doc = r" Raw transaction byte limit exceeded."]
    #[error("raw transaction exceeds byte limit")]
    TransactionTooLarge,
    #[doc = r" Requires retained JSON."]
    #[error("transaction decoder requires JSON")]
    UnsupportedEncoding,
    #[doc = r" Malformed JSON, excessive nesting or duplicate keys at any depth."]
    #[error("invalid native transaction JSON: {0}")]
    InvalidJson(Cause),
    #[doc = r" Required native field absent."]
    #[error("missing native transaction field: {0}")]
    MissingField(&'static str),
    #[doc = r" Invalid native field."]
    #[error("invalid native transaction field: {0}: {1}")]
    InvalidField(&'static str, Cause),
    #[doc = r" Malformed protobuf transaction row or nested message."]
    #[error("invalid retained LND protobuf transaction: {0}")]
    InvalidProtobuf(Cause),
    #[doc = r" Consensus transaction cannot be decoded in full."]
    #[error("invalid consensus transaction: {0}")]
    InvalidTransaction(Cause),
    #[doc = r" Explicit parsed metadata contradicts consensus bytes."]
    #[error("native transaction field contradicts consensus bytes: {0}")]
    ConflictingField(&'static str),
}
