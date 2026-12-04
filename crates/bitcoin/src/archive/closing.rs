#![doc = r" Bounded portable custody for retained cooperative-close applications."]

use super::{ArchiveEvidence, ArchiveOutPoint, FundingPartyBindingInput};
use bitcoin::{Network, ScriptBuf, secp256k1::PublicKey};
use clams_source::OriginalPayload;
use serde::{Deserialize, Serialize};

#[doc = r" One retained cooperative close and its typed supporting assertions."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClosingApplicationInput {
    #[doc = r" Explicit independently confirmed active-chain selection."]
    pub active_spend: Option<Box<super::ActiveChainSpendInput>>,
    #[doc = r" Primary application evidence identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Original application bytes, retained without typed reserialization."]
    pub original: OriginalPayload,
    #[doc = r" Canonical closing transaction identifier."]
    pub txid: String,
    #[doc = r" Exact retained closing transaction observation."]
    pub observed_transaction: ArchiveEvidence,
    #[doc = r" Exact retained funding parent observation."]
    pub funding_transaction: ArchiveEvidence,
    #[doc = r" Complete protocol assertions and negotiated close construction."]
    pub protocol: ClosingProtocolInput,
    #[doc = r" Both participants in the protocol funding-key order."]
    pub parties: [FundingPartyBindingInput; 2],
}

#[doc = r" Complete protocol facts needed by the pure close preparer."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClosingProtocolInput {
    #[doc = r" Caller-asserted Bitcoin network."]
    pub network: Network,
    #[doc = r" Exact funding output spent by the close transaction."]
    pub funding_outpoint: ArchiveOutPoint,
    #[doc = r" Distinct compressed funding keys in protocol order."]
    pub funding_keys: [PublicKey; 2],
    #[doc = r" Final channel balances before close fees."]
    pub final_balances_msat: [u64; 2],
    #[doc = r" Agreed shutdown or simple-close output scripts."]
    pub scripts: [ScriptBuf; 2],
    #[doc = r" Negotiated fee, distinct from the actual miner fee."]
    pub fee_sat: u64,
    #[doc = r" Agreed close construction."]
    pub protocol: ClosingProtocolTermsInput,
    #[doc = r" Whether shutdown-any-segwit was negotiated."]
    pub shutdown_anysegwit: bool,
    #[doc = r" Caller assertion that no protocol obligations remain."]
    pub settled: bool,
    #[doc = r" Funding, state, and negotiation evidence in that order."]
    pub evidence: [ArchiveEvidence; 3],
}

#[doc = r" Explicit cooperative-close construction terms."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ClosingProtocolTermsInput {
    #[doc = r" Original `closing_signed` construction."]
    Legacy {
        #[doc = r" Original funder and negotiated fee payer."]
        funder: ClosingSideInput,
        #[doc = r" Dust threshold asserted by each signer."]
        dust_limits_sat: [u64; 2],
    },
    #[doc = r" Negotiated `option_simple_close` construction."]
    Simple {
        #[doc = r" Sender of the selected close-complete message."]
        closer: ClosingSideInput,
    },
}

#[doc = r" One of the two protocol participants."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosingSideInput {
    #[doc = r" First funding key."]
    First,
    #[doc = r" Second funding key."]
    Second,
}

#[doc = r" Post-serde bounds for one retained closing application."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct ClosingApplicationLimits {
    #[doc = r" Maximum count: one application, active spend, protocol and two parties."]
    pub max_items: usize,
    #[doc = r" Maximum size of one retained payload."]
    pub max_payload_bytes: usize,
    #[doc = r" Maximum aggregate size of retained payloads and protocol scripts."]
    pub max_nested_bytes: usize,
    #[doc = r" Maximum size of one protocol script."]
    pub max_script_bytes: usize,
}

impl ClosingApplicationLimits {
    #[doc = r" Constructs explicit closing application validation limits."]
    #[must_use]
    pub const fn new(
        max_items: usize,
        max_payload_bytes: usize,
        max_nested_bytes: usize,
        max_script_bytes: usize,
    ) -> Self {
        Self {
            max_items,
            max_payload_bytes,
            max_nested_bytes,
            max_script_bytes,
        }
    }
}

impl Default for ClosingApplicationLimits {
    fn default() -> Self {
        Self::new(4_096, 4 * 1024 * 1024, 4 * 1024 * 1024, 4 * 1024 * 1024)
    }
}

#[doc = r" Semantic failure found after a closing application decoded successfully."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClosingApplicationError {
    #[doc = r" A bounded collection or payload aggregate exceeded policy."]
    #[error("closing application bound exceeded: {0}")]
    Bound(&'static str),
    #[doc = r" A required identity or text field is malformed."]
    #[error("closing application identity is invalid: {0}")]
    Identity(&'static str),
    #[doc = r" A transaction or block hash field did not parse."]
    #[error("closing application {name} hash is invalid: {source}")]
    Hash {
        #[doc = r" The malformed field."]
        name: &'static str,
        #[doc = r" The parse failure."]
        #[source]
        source: bitcoin::hashes::hex::HexToArrayError,
    },
    #[doc = r" A repeated identity carries contradictory facts."]
    #[error("closing application identity conflict: {0}")]
    Conflict(&'static str),
}

impl ClosingApplicationError {
    #[doc = r" Builds a `map_err` constructor for a hash field which failed to parse."]
    pub(crate) const fn hash(
        name: &'static str,
    ) -> impl FnOnce(bitcoin::hashes::hex::HexToArrayError) -> Self {
        move |source| Self::Hash { name, source }
    }
}

pub(super) mod validation;
pub use validation::validate_closing_application;

