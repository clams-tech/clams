#![doc = r" Validated transfer endpoints for ordinary settled Lightning activity."]

mod bind;
mod capture;
mod fingerprint;
mod input;
mod movement;

pub use input::{
    LightningAssetLocationInput, LightningCorrelationInput, LightningHtlcPartInput,
    LightningInternalRoutingFeeInput, LightningMovementFeeInput, LightningMovementInput,
    LightningPaymentAttemptAmountsInput, LightningSettlementRailInput,
    LightningTransferEndpointInput, LightningTransferSourceInput, MAX_LIGHTNING_TRANSFER_ITEMS,
};

use bitcoin::hashes::{Hash, HashEngine, sha256};
use clams_ledger::{Amount, AssetId, ConnectionId, DateTime, EntrySide, LineId, Utc};
use serde::{Deserialize, Serialize};

use super::{ManagedTransferError, TransferDirection};
use crate::lightning::{
    LightningActivity, LightningReconcileOutcome, ResolvedLightningActivity, SettlementAttribution,
    plan_lightning_activity, reconcile_lightning,
};
use crate::{AccountRole, JournalPlan};

#[doc = r" A validated complete Lightning source snapshot; deserialization revalidates it."]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "LightningTransferEndpointInput")]
pub struct LightningTransferEndpoint {
    facts: LightningTransferEndpointInput,
    plan: JournalPlan,
}

impl Serialize for LightningTransferEndpoint {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.facts.serialize(serializer)
    }
}

impl From<LightningTransferEndpoint> for LightningTransferEndpointInput {
    fn from(value: LightningTransferEndpoint) -> Self {
        value.facts
    }
}

impl TryFrom<LightningTransferEndpointInput> for LightningTransferEndpoint {
    type Error = ManagedTransferError;

    fn try_from(facts: LightningTransferEndpointInput) -> Result<Self, Self::Error> {
        let asset = facts.asset()?;
        if let LightningTransferSourceInput::Movement(movement) = &facts.source {
            let movement = movement.canonical()?;
            let plan = movement.plan(asset)?;
            return Ok(Self {
                facts: LightningTransferEndpointInput {
                    asset_id: asset.to_string(),
                    revision: facts.revision,
                    source: LightningTransferSourceInput::Movement(movement),
                },
                plan,
            });
        }
        let source = facts.source.bind()?;
        let resolved = resolve_single(source)?;
        let plan = plan_lightning_activity(&resolved, asset)?;
        validate_principal_lines(
            &plan,
            facts.source.direction(),
            facts.source.principal_msat(),
        )?;
        let facts =
            LightningTransferEndpointInput::try_from_resolved(&resolved, asset, facts.revision)?;
        Ok(Self { facts, plan })
    }
}

impl LightningTransferEndpoint {
    #[doc = r" Captures one already reconciled external payment or invoice at a positive revision."]
    #[doc = r""]
    #[doc = r" Existing owned-wallet attribution, settlement links, routing links, on-chain"]
    #[doc = r" fallback and claim custody are rejected instead of being overwritten."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error for unsupported attribution or incomplete/invalid source facts."]
    pub fn try_new(
        source: &ResolvedLightningActivity,
        asset: AssetId,
        revision: u64,
    ) -> Result<Self, ManagedTransferError> {
        let facts = LightningTransferEndpointInput::try_from_resolved(source, asset, revision)?;
        Self::try_from(facts)
    }

    #[doc = r" Returns the canonical retained transport facts."]
    #[must_use]
    pub const fn facts(&self) -> &LightningTransferEndpointInput {
        &self.facts
    }

    #[doc = r" Exact journal identity produced by Lightning source reconciliation."]
    #[must_use]
    pub fn source_id(&self) -> &str {
        self.plan.id().as_str()
    }

    #[doc = r" Native source identifier, scoped by the retained network, kind and wallet."]
    #[must_use]
    pub fn native_source_id(&self) -> &str {
        self.facts.source.native_source_id()
    }

    #[doc = r" Logical Lightning wallet identity."]
    #[must_use]
    pub fn wallet_id(&self) -> &str {
        self.facts.source.wallet_id()
    }

    #[doc = r" Explicit BTC asset identity."]
    #[must_use]
    pub fn asset_id(&self) -> &str {
        &self.facts.asset_id
    }

    #[doc = r" Canonical Bitcoin network name."]
    #[must_use]
    pub fn network(&self) -> &str {
        self.facts.source.network()
    }

    #[doc = r" Caller-owned positive source revision."]
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.facts.revision
    }

    #[doc = r" Principal direction excluding routing or liquidity fees."]
    #[must_use]
    pub const fn direction(&self) -> TransferDirection {
        self.facts.source.direction()
    }

    #[doc = r" Gross transferred principal in millisatoshis."]
    #[must_use]
    pub const fn principal_msat(&self) -> u64 {
        self.facts.source.principal_msat()
    }

    #[doc = r" Explicit payer routing fee or recipient liquidity fee."]
    #[must_use]
    pub const fn fee_msat(&self) -> u64 {
        self.facts.source.fee_msat()
    }

    #[doc = r" Source settlement time."]
    #[must_use]
    pub const fn settled_at(&self) -> DateTime<Utc> {
        self.plan.timestamp()
    }

    #[doc = r" Typed wallet identity."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an identity error if retained facts are invalid."]
    pub fn wallet(&self) -> Result<ConnectionId, ManagedTransferError> {
        Ok(self.wallet_id().parse()?)
    }

    #[doc = r" Typed asset identity."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an identity error if retained facts are invalid."]
    pub fn asset(&self) -> Result<AssetId, ManagedTransferError> {
        Ok(self.asset_id().parse()?)
    }

    #[doc = r" Reproduces the independently planned original source event."]
    #[doc = r" # Errors"]
    #[doc = r" This infallible clone uses `Result` consistently with other endpoints."]
    pub fn plan(&self) -> Result<JournalPlan, ManagedTransferError> {
        Ok(self.plan.clone())
    }

    #[doc = r" Exact source principal counterlegs, including MPP and invoice overpayment lines."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if retained source validation no longer identifies all principal."]
    pub fn principal_line_ids(&self) -> Result<Vec<LineId>, ManagedTransferError> {
        let lines = principal_lines(&self.plan)
            .map(|line| line.line_id().clone())
            .collect::<Vec<_>>();
        if lines.is_empty() {
            return Err(ManagedTransferError::InvalidEndpoint);
        }
        Ok(lines)
    }

    #[doc = r" Commits to every canonical source fact and revision."]
    #[must_use]
    pub fn fingerprint(&self) -> [u8; 32] {
        let mut engine = sha256::Hash::engine();
        engine.input(b"clams:lightning-transfer-endpoint:v1");
        fingerprint::hash_facts(&mut engine, &self.facts);
        sha256::Hash::from_engine(engine).to_byte_array()
    }
}

fn resolve_single(
    source: input::BoundLightningSource,
) -> Result<ResolvedLightningActivity, ManagedTransferError> {
    let outcomes = match source {
        input::BoundLightningSource::Payment(payment) => reconcile_lightning(&[payment], &[], &[]),
        input::BoundLightningSource::Invoice(invoice) => reconcile_lightning(&[], &[invoice], &[]),
    };
    match outcomes.into_iter().next() {
        Some(LightningReconcileOutcome::Resolved { mut activities, .. })
            if activities.len() == 1 =>
        {
            Ok(activities.remove(0))
        }
        _ => Err(ManagedTransferError::InvalidEndpoint),
    }
}

fn principal_lines(plan: &JournalPlan) -> impl Iterator<Item = &crate::PostingIntent> {
    plan.postings().iter().filter(|line| {
        matches!(
            line.account_role(),
            AccountRole::Counterparty | AccountRole::Overpayment
        )
    })
}

fn validate_principal_lines(
    plan: &JournalPlan,
    direction: TransferDirection,
    principal_msat: u64,
) -> Result<(), ManagedTransferError> {
    let expected_side = match direction {
        TransferDirection::Withdrawal => EntrySide::Debit,
        TransferDirection::Deposit => EntrySide::Credit,
    };
    let mut total = Amount::from_msats(0);
    for line in principal_lines(plan) {
        if line.side() != expected_side {
            return Err(ManagedTransferError::InvalidEndpoint);
        }
        total = total.checked_add(line.amount())?;
    }
    (total == Amount::from_msats(principal_msat))
        .then_some(())
        .ok_or(ManagedTransferError::InvalidEndpoint)
}

fn require_external(attribution: &SettlementAttribution) -> Result<(), ManagedTransferError> {
    matches!(attribution, SettlementAttribution::External)
        .then_some(())
        .ok_or(ManagedTransferError::InvalidEndpoint)
}

pub(super) fn activity_source(
    source: &ResolvedLightningActivity,
) -> Result<&LightningActivity, ManagedTransferError> {
    match source.kind() {
        activity @ (LightningActivity::Payment { attribution, .. }
        | LightningActivity::Invoice { attribution, .. }) => {
            require_external(attribution)?;
            Ok(activity)
        }
        LightningActivity::Forward { .. } => Err(ManagedTransferError::InvalidEndpoint),
    }
}
