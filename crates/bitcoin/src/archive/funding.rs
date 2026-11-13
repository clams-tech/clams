#![doc = r" Bounded portable custody for typed funding applications."]

use super::{ArchiveEvidence, ArchiveOutPoint};
use clams_ledger::ConnectionId;
use clams_source::OriginalPayload;
use serde::{Deserialize, Serialize};

#[doc = r" One retained typed funding application and its supporting archive evidence."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FundingApplicationInput {
    #[doc = r" Primary application evidence identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Supporting original application bytes; typed fields are independent."]
    pub original: OriginalPayload,
    #[doc = r" Canonical transaction identity used by the rebuildable index."]
    pub txid: String,
    #[doc = r" Exact transaction observation evidence identity."]
    pub observed_transaction: ArchiveEvidence,
    #[doc = r" Typed protocol observations, possibly empty until core review."]
    pub protocol: Vec<FundingProtocolInput>,
    #[doc = r" Typed channel bindings, possibly empty until core review."]
    pub channels: Vec<FundingChannelBindingInput>,
    #[doc = r" Explicit fee assertions, possibly empty until core review."]
    pub fees: Vec<FundingFeeBindingInput>,
    #[doc = r" Optional independent current-chain selection, preserving all candidates."]
    pub active_spend: Option<Box<super::ActiveChainSpendInput>>,
    #[doc = r" Exact parent applications for direct delayed-claim inputs."]
    #[serde(default)]
    pub claims: Vec<FundingClaimInput>,
}

#[doc = r" A direct claim input; recognition is established by engine processing, never this DTO."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FundingClaimInput {
    #[doc = r" Exact input index in this funding transaction."]
    pub input_index: u32,
    #[doc = r" Confirmed historical commitment creating the claim."]
    pub commitment_txid: String,
    #[doc = r" Exact retained historical accounting application to process first."]
    pub commitment_application: ArchiveEvidence,
}

#[doc = r" A protocol-specific funding output observation."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FundingProtocolInput {
    #[doc = r" Supporting protocol evidence identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Funding output identity."]
    pub outpoint: ArchiveOutPoint,
    #[doc = r" Optional two-party funding keys."]
    pub funding_keys: Option<[bitcoin::secp256k1::PublicKey; 2]>,
    #[doc = r" Optional protocol terms."]
    pub terms: Option<FundingTermsInput>,
}

#[doc = r" Versioned protocol funding terms retained for core review."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum FundingTermsInput {
    #[doc = r" Version one single-funder terms."]
    V1 {
        #[doc = r" Funder key."]
        funder: bitcoin::secp256k1::PublicKey,
        #[doc = r" Push amount in millisatoshis."]
        push_msat: u64,
    },
    #[doc = r" Version two two-party contribution terms."]
    V2 {
        #[doc = r" The two asserted contributions."]
        contributions: [FundingContributionInput; 2],
    },
}

#[doc = r" One party's contribution in version two funding terms."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FundingContributionInput {
    #[doc = r" Contributing funding key."]
    pub funding_key: bitcoin::secp256k1::PublicKey,
    #[doc = r" Contribution in satoshis."]
    pub amount_sat: u64,
}

#[doc = r" Binding between a funding output, parties, and policy."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FundingChannelBindingInput {
    #[doc = r" Funding output identity."]
    pub outpoint: ArchiveOutPoint,
    #[doc = r" Exactly the two asserted parties."]
    pub parties: [FundingPartyBindingInput; 2],
    #[doc = r" Treatment of the protocol push amount."]
    pub push_treatment: FundingPushTreatmentInput,
    #[doc = r" Evidence for the channel policy assertion."]
    pub policy_evidence: ArchiveEvidence,
}

#[doc = r" One funding key's ownership scope and supporting evidence."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FundingPartyBindingInput {
    #[doc = r" Party funding key."]
    pub funding_key: bitcoin::secp256k1::PublicKey,
    #[doc = r" Accounting scope asserted for this party."]
    pub party: FundingPartyScopeInput,
    #[doc = r" Supporting party evidence identity."]
    pub evidence: ArchiveEvidence,
}

#[doc = r" Wallet scope asserted for a funding party."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum FundingPartyScopeInput {
    #[doc = r" Party controlled by the paired logical wallets."]
    Owned {
        #[doc = r" Lightning wallet connection."]
        #[serde(with = "super::codec::connection_id")]
        lightning_wallet: ConnectionId,
        #[doc = r" On-chain wallet connection."]
        #[serde(with = "super::codec::connection_id")]
        onchain_wallet: ConnectionId,
    },
    #[doc = r" Party outside the application's wallet scope."]
    External,
    #[doc = r" Party scope remains unresolved."]
    Unknown,
}

#[doc = r" Economic treatment of a protocol push amount."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum FundingPushTreatmentInput {
    #[doc = r" Treat the push as counterparty value."]
    Counterparty,
    #[doc = r" Treat the push as a liquidity fee."]
    LiquidityFee,
}

#[doc = r" One explicit funding fee assertion."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FundingFeeBindingInput {
    #[doc = r" Fee source scope."]
    pub source: FundingFeeSourceInput,
    #[doc = r" Accounting treatment for the fee."]
    pub treatment: FundingFeeTreatmentInput,
    #[doc = r" Fee amount in millisatoshis."]
    pub amount_msats: u64,
    #[doc = r" Supporting fee evidence identity."]
    pub evidence: ArchiveEvidence,
}

#[doc = r" Source scope for a funding fee."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FundingFeeSourceInput {
    #[doc = r" A named local wallet."]
    Wallet(ConnectionId),
    #[doc = r" External fee source."]
    External,
    #[doc = r" Fee source remains unresolved."]
    Unknown,
}

impl Serialize for FundingFeeSourceInput {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "kind", content = "value", rename_all = "snake_case")]
        enum Wire<'a> {
            Wallet(&'a str),
            External,
            Unknown,
        }
        match self {
            Self::Wallet(value) => Wire::Wallet(&value.to_string()).serialize(serializer),
            Self::External => Wire::External.serialize(serializer),
            Self::Unknown => Wire::Unknown.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for FundingFeeSourceInput {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(
            tag = "kind",
            content = "value",
            rename_all = "snake_case",
            deny_unknown_fields
        )]
        enum Wire {
            Wallet(String),
            External,
            Unknown,
        }
        match Wire::deserialize(deserializer)? {
            Wire::Wallet(value) => value
                .parse()
                .map(Self::Wallet)
                .map_err(serde::de::Error::custom),
            Wire::External => Ok(Self::External),
            Wire::Unknown => Ok(Self::Unknown),
        }
    }
}

#[doc = r" Accounting treatment for a funding fee."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum FundingFeeTreatmentInput {
    #[doc = r" On-chain mining fee."]
    Mining,
    #[doc = r" Explicit economic burn."]
    Burn,
}
