#![doc = r" Validated whole-transaction ordinary movements shared by postings and lots."]
use super::dispatch::{
    first_missing_owned_input_amount, first_unknown_ownership, specialized_or_unknown_purpose,
};
use super::{
    ActivityKind, AssetId, BTreeSet, ConnectionId, OutputPurpose, Ownership, PlanError,
    PlanOutcome, ResolvedBitcoinTransaction, ReviewReason, SkipReason, checked_add, output_total,
};
use crate::BitcoinActivityKind;
use ::bitcoin::{Network, Txid};
use clams_ledger::{Amount, DateTime, EntrySide, JournalId, Utc};

#[doc = r" Maximum inputs, outputs, sources, or scope members retained in an ordinary flow."]
pub const MAX_ORDINARY_BITCOIN_FLOW_ITEMS: usize = 4096;

#[doc = r" Result of validating a complete ordinary transaction for movement composition."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrdinaryBitcoinFlowOutcome {
    #[doc = r" A confirmed single-wallet spend or externally funded receipt."]
    Flow(OrdinaryBitcoinFlow),
    #[doc = r" No positive local wallet value is present."]
    Skipped(SkipReason),
    #[doc = r" Evidence or the supported economic boundary prevents decomposition."]
    NeedsReview(ReviewReason),
}

#[doc = r" Whole-transaction facts with a validated single sender or external funding."]
#[doc = r""]
#[doc = r" The retained transaction binds all outputs, including change, outside outputs,"]
#[doc = r" burns and zero-value outputs, to their actual indexes and source provenance."]
#[doc = r" Wallet custody is not a claim about beneficial ownership or tax treatment."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrdinaryBitcoinFlow {
    transaction: Box<ResolvedBitcoinTransaction>,
    spend: Option<SpendFlow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SpendFlow {
    pub sender: ConnectionId,
    pub gross_inputs_sats: u64,
    pub fee_sats: u64,
}

impl OrdinaryBitcoinFlow {
    #[doc = r" Returns the complete reconciled source, confirmation and exact movement facts."]
    #[must_use]
    pub fn transaction(&self) -> &ResolvedBitcoinTransaction {
        &self.transaction
    }

    #[doc = r" Returns the sole spending wallet, or none for an externally funded receipt."]
    #[must_use]
    pub fn sender(&self) -> Option<ConnectionId> {
        self.spend.map(|spend| spend.sender)
    }

    #[doc = r" Returns gross owned input value before outputs, change and the miner fee."]
    #[must_use]
    pub fn gross_owned_inputs_sats(&self) -> u64 {
        self.spend.map_or(0, |spend| spend.gross_inputs_sats)
    }

    #[doc = r" Returns the actual single sender's miner fee; external receipts return zero."]
    #[doc = r" An external provider's transaction fee is never attributed to a local wallet."]
    #[must_use]
    pub fn sender_fee_sats(&self) -> u64 {
        self.spend.map_or(0, |spend| spend.fee_sats)
    }

    #[doc = r" Builds journal postings from this same validated movement calculation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if deterministic posting identifiers cannot be represented."]
    pub fn plan(&self, asset: AssetId) -> Result<PlanOutcome, PlanError> {
        match self.spend {
            Some(spend) => super::flows::plan_spend_flow(&self.transaction, asset, spend),
            None => super::plan_receive(
                &self.transaction,
                asset,
                crate::BitcoinActivityKind::Receive,
            ),
        }
    }
}

#[doc = r" Decomposes one confirmed ordinary single-wallet spend or external receipt."]
#[doc = r""]
#[doc = r" This validates purpose, complete ownership and maturity before retaining the"]
#[doc = r" full reconciled source. Coinbase rewards and all explicit collaborative"]
#[doc = r" allocations require separate composition. Bounds are checked before copying."]
#[doc = r" Existing journal planning can still support those other transaction families."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error if exact input or output totals overflow."]
pub fn decompose_ordinary_bitcoin_transaction(
    transaction: &ResolvedBitcoinTransaction,
) -> Result<OrdinaryBitcoinFlowOutcome, PlanError> {
    use OrdinaryBitcoinFlowOutcome::{Flow, NeedsReview, Skipped};
    if [
        transaction.inputs().len(),
        transaction.outputs().len(),
        transaction.sources().len(),
        transaction.ownership_scope().connections().len(),
    ]
    .into_iter()
    .any(|count| count > MAX_ORDINARY_BITCOIN_FLOW_ITEMS)
    {
        return Ok(NeedsReview(ReviewReason::OrdinaryFlowLimitExceeded));
    }
    if let Some(reason) = specialized_or_unknown_purpose(transaction)
        .or_else(|| first_missing_owned_input_amount(transaction))
        .or_else(|| first_unknown_ownership(transaction))
    {
        return Ok(NeedsReview(reason));
    }
    if transaction.provenance().is_coinbase() {
        return Ok(NeedsReview(ReviewReason::CoinbaseFlowUnsupported));
    }
    if transaction.allocation().is_some() {
        return Ok(NeedsReview(ReviewReason::CollaborativeFlowUnsupported));
    }
    let has_owned_input = transaction.inputs().iter().any(|input| {
        input.amount_sats().is_some_and(|value| value > 0)
            && matches!(input.ownership(), Ownership::Owned(_))
    });
    let has_owned_output = transaction.outputs().iter().any(|output| {
        output.amount_sats() > 0
            && output.purpose() != OutputPurpose::Burn
            && matches!(output.ownership(), Ownership::Owned(_))
    });
    if !has_owned_input && !has_owned_output {
        return Ok(Skipped(SkipReason::NoWalletValue));
    }
    if transaction.confirmation().is_none() {
        return Ok(NeedsReview(ReviewReason::Unconfirmed));
    }
    let spend = if has_owned_input {
        match spend_flow(transaction)? {
            Ok(Some(spend)) => Some(spend),
            Ok(None) => None,
            Err(reason) => return Ok(NeedsReview(reason)),
        }
    } else {
        None
    };
    Ok(Flow(OrdinaryBitcoinFlow {
        transaction: Box::new(transaction.clone()),
        spend,
    }))
}

#[doc = r" Plans an externally funded wallet receipt using a source-reported effective"]
#[doc = r" transaction time rather than asserting that time is the block timestamp."]
#[doc = r""]
#[doc = r" Callers must validate the node-specific transaction, ownership, purpose,"]
#[doc = r" confirmation and amount evidence before calling this function. The plan"]
#[doc = r" records a wallet asset debit and an unresolved counterparty credit. It does"]
#[doc = r" not assign sender fees or infer income, equity, or another economic purpose."]
#[doc = r" The stable journal identity is the Bitcoin network and transaction ID."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error if deterministic posting or journal identifiers cannot be"]
#[doc = r" represented."]
pub fn plan_node_wallet_external_receipt_at(
    network: Network,
    txid: Txid,
    wallet: ConnectionId,
    asset: AssetId,
    effective_at: DateTime<Utc>,
    amount_sats: u64,
) -> Result<PlanOutcome, PlanError> {
    if amount_sats == 0 {
        return Ok(PlanOutcome::Skipped(SkipReason::NoWalletValue));
    }

    let journal_id = JournalId::new(&format!("bitcoin:{network}:{txid}"))
        .map_err(|source| PlanError::JournalId { source })?;
    let amount = Amount::from_sats(amount_sats);
    let wallet_asset = super::posting(
        "node-wallet-receipt:wallet".to_owned(),
        wallet,
        asset,
        EntrySide::Debit,
        amount,
        super::AccountRole::WalletAsset,
        crate::BitcoinActivityKind::Receive,
    )?;
    let counterparty = super::posting(
        "node-wallet-receipt:counterparty".to_owned(),
        wallet,
        asset,
        EntrySide::Credit,
        amount,
        super::AccountRole::Counterparty,
        crate::BitcoinActivityKind::Receive,
    )?;

    Ok(PlanOutcome::Planned(super::JournalPlan::new(
        journal_id,
        effective_at,
        ActivityKind::Bitcoin(BitcoinActivityKind::Receive),
        vec![wallet_asset, counterparty],
    )))
}

pub(super) fn spend_flow(
    transaction: &ResolvedBitcoinTransaction,
) -> Result<Result<Option<SpendFlow>, ReviewReason>, PlanError> {
    let mut owners = BTreeSet::new();
    let mut total_inputs = 0_u64;
    for input in transaction.inputs() {
        match input.ownership() {
            Ownership::Owned(owner) => {
                let Some(value) = input.amount_sats() else {
                    return Ok(Err(ReviewReason::MissingOwnedInputAmount {
                        previous_output: input.previous_output(),
                    }));
                };
                owners.insert(owner);
                total_inputs = checked_add(total_inputs, value, "input total")?;
            }
            Ownership::OutsideScope if input.amount_sats() != Some(0) => {
                return Ok(Err(ReviewReason::ExternalCoInput {
                    previous_output: input.previous_output(),
                }));
            }
            Ownership::Unknown if input.amount_sats().is_none() => {
                return Ok(Err(ReviewReason::UnknownInputOwnership {
                    previous_output: input.previous_output(),
                }));
            }
            Ownership::OutsideScope | Ownership::Unknown => {}
        }
    }
    if owners.len() > 1 {
        return Ok(Err(ReviewReason::MultipleInputOwners {
            owners: owners.into_iter().collect(),
        }));
    }
    let Some(sender) = owners.first().copied() else {
        return Ok(Ok(None));
    };
    let total_outputs = output_total(transaction)?;
    let Some(fee_sats) = total_inputs.checked_sub(total_outputs) else {
        return Ok(Err(ReviewReason::OutputsExceedInputs {
            total_inputs_sats: total_inputs,
            total_outputs_sats: total_outputs,
        }));
    };
    Ok(Ok(Some(SpendFlow {
        sender,
        gross_inputs_sats: total_inputs,
        fee_sats,
    })))
}
