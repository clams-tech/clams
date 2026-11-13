#![doc = "`BitcoinArchiveOptions`: explicit standard-chart policy for offline ordinary Bitcoin accounting."]

use clams_chart::ChartOfAccounts;
use clams_core::transaction::TransactionPreparationLimits;
use clams_journal::rules::RuleConfig;
use clams_ledger::AssetId;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

#[doc = r" Explicit standard-chart policy used for offline ordinary Bitcoin accounting."]
#[derive(Debug, Clone)]
pub struct BitcoinArchiveOptions {
    #[doc = r" Bitcoin accounting asset identity."]
    pub asset: AssetId,
    #[doc = r" The live chart of accounts that every account rule must refer into."]
    pub chart: ChartOfAccounts,
    #[doc = r" User overrides layered over the standard Bitcoin defaults."]
    pub user_rules: RuleConfig,
    #[doc = r" Bounds applied to each pure evidence preparation and accounting call."]
    pub preparation: TransactionPreparationLimits,
    #[doc = "Explicit collaborative allocation from the issue owner's captured connection policy."]
    pub allocation: Option<clams_core::bitcoin::AllocationClaim>,
}

#[doc = r" Identity of a policy-bound funding capture without live source reads."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FundingRetainedIdentity {
    #[doc = r" Original policy document digest."]
    pub policy: [u8; 32],
    #[doc = r" Typed application digest."]
    pub application: [u8; 32],
    #[doc = r" Stable caller identity, including source/owner bindings and all limits."]
    pub caller: [u8; 32],
}

pub(crate) fn funding_application_digest(
    application: &clams_bitcoin::archive::FundingApplicationInput,
) -> Result<[u8; 32], super::ProjectionError> {
    clams_bitcoin::archive::validate_funding_application(
        application,
        clams_bitcoin::archive::FundingApplicationLimits::default(),
    )
    .map_err(super::ProjectionError::invalid_because(
        "funding application is invalid",
    ))?;
    let value = FundingApplicationPolicyView {
        evidence: &application.evidence,
        original: &application.original,
        txid: &application.txid,
        observed_transaction: &application.observed_transaction,
        protocol: &application.protocol,
        channels: &application.channels,
        fees: &application.fees,
        active_spend: application.active_spend.as_deref(),
        claims: &application.claims,
    };
    Ok(Sha256::digest(serde_json::to_vec(&value)?).into())
}

#[derive(Serialize)]
struct FundingApplicationPolicyView<'a> {
    evidence: &'a clams_bitcoin::archive::ArchiveEvidence,
    original: &'a clams_source::OriginalPayload,
    txid: &'a str,
    observed_transaction: &'a clams_bitcoin::archive::ArchiveEvidence,
    protocol: &'a [clams_bitcoin::archive::FundingProtocolInput],
    channels: &'a [clams_bitcoin::archive::FundingChannelBindingInput],
    fees: &'a [clams_bitcoin::archive::FundingFeeBindingInput],
    active_spend: Option<&'a clams_bitcoin::archive::ActiveChainSpendInput>,
    claims: &'a [clams_bitcoin::archive::FundingClaimInput],
}

#[doc = r" Rejects a retained funding identity whose application digest differs from the application."]
pub(crate) fn check_funding_identity(
    identity: Option<&FundingRetainedIdentity>,
    application: &clams_bitcoin::archive::FundingApplicationInput,
) -> Result<(), String> {
    let Some(identity) = identity else {
        return Ok(());
    };
    let digest = funding_application_digest(application).map_err(|error| error.to_string())?;
    if digest != identity.application {
        return Err("retained funding application identity changed".into());
    }
    Ok(())
}

impl BitcoinArchiveOptions {
    pub(crate) fn new(asset: AssetId, chart: ChartOfAccounts, user_rules: RuleConfig) -> Self {
        Self {
            asset,
            chart,
            user_rules,
            preparation: TransactionPreparationLimits::default(),
            allocation: None,
        }
    }

    #[doc = r" Sets whether the ordinary-wallet fallbacks apply: unknown inputs are unowned,"]
    #[doc = r" unknown purposes are ordinary, observed spends are complete."]
    pub(crate) const fn apply_wallet_defaults(&mut self, ordinary_wallet: bool) {
        self.preparation.unknown_ownership_unowned = ordinary_wallet;
        self.preparation.unknown_purpose_ordinary = ordinary_wallet;
        self.preparation.observed_spends_complete = ordinary_wallet;
    }
}
