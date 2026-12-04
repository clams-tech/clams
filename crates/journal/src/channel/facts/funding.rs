#![doc = "Channel transaction constructors and funding fact validation."]
use super::super::NodeWalletFundingTime;
use super::{
    BTreeMap, ChannelId, ChannelParty, ChannelTransaction, ConnectionId, FeeAllocation, FeeSource,
    FeeTreatment, InputDisposition, LifecycleFactsError, OutPoint, OutputDisposition, PartySide,
    PurposePolicy, ResolvedBitcoinTransaction, Txid, checked_sum, transaction_fee,
    validate_fee_allocations, validate_fee_sources, validate_input_dispositions,
    validate_output_dispositions,
};
use clams_ledger::Timestamp;

impl ChannelTransaction {
    #[doc = r" Validates references, positive role evidence, wallet ownership, and exact"]
    #[doc = r" transaction fee allocation."]
    #[doc = r""]
    #[doc = r" Missing input values, unconfirmed status, unknown roles, and unknown fee"]
    #[doc = r" payers remain representable so planners can return a typed review outcome."]
    #[doc = r" Known fee shares must sum to the actual fee whenever every input value is"]
    #[doc = r" known."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`LifecycleFactsError`] for duplicate/missing role references,"]
    #[doc = r" mismatched wallet ownership, value overflow, outputs"]
    #[doc = r" exceeding known inputs, or an incorrect exact fee allocation."]
    pub fn try_new(
        transaction: ResolvedBitcoinTransaction,
        inputs: Vec<InputDisposition>,
        outputs: Vec<OutputDisposition>,
        fee_allocations: Vec<FeeAllocation>,
    ) -> Result<Self, LifecycleFactsError> {
        Self::try_new_with_purpose_policy(
            transaction,
            inputs,
            outputs,
            fee_allocations,
            PurposePolicy::Exact,
        )
    }

    #[doc = r" Constructs channel transaction facts for node-wallet funding only."]
    #[doc = r""]
    #[doc = r" This constructor keeps unresolved Bitcoin purposes unresolved. It allows"]
    #[doc = r" the funding wallet's exact `Owned` evidence"]
    #[doc = r" to be interpreted as ordinary wallet inputs or change in this"]
    #[doc = r" node-wallet opening path. All other unknown purposes remain invalid."]
    #[doc = r" The transaction must be unconfirmed by generic Bitcoin evidence, and the"]
    #[doc = r" supplied node source must be among its observation sources."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`LifecycleFactsError`] for a generic confirmation, source"]
    #[doc = r" mismatch, unsupported purpose resolution, or any ordinary channel fact"]
    #[doc = r" validation failure."]
    pub fn try_new_node_wallet_funding(
        transaction: ResolvedBitcoinTransaction,
        inputs: Vec<InputDisposition>,
        outputs: Vec<OutputDisposition>,
        fee_allocations: Vec<FeeAllocation>,
        node_time: NodeWalletFundingTime,
        funder_wallet: Option<ConnectionId>,
    ) -> Result<Self, LifecycleFactsError> {
        check_node_wallet(&transaction, node_time)?;
        Self::try_new_with_purpose_policy(
            transaction,
            inputs,
            outputs,
            fee_allocations,
            funder_wallet.map_or(PurposePolicy::Exact, PurposePolicy::NodeWalletFunder),
        )
    }

    #[doc = r" Constructs channel transaction facts for a node-wallet opening this"]
    #[doc = r" wallet and an external peer funded together."]
    #[doc = r""]
    #[doc = r" The wallet's exact `Owned` values may be its ordinary inputs or change, as"]
    #[doc = r" in [`Self::try_new_node_wallet_funding`], and values no wallet in scope"]
    #[doc = r" owns may be the peer's external inputs or change."]
    #[doc = r" The generic-confirmation and node-source rules are the same."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`LifecycleFactsError`] for a generic confirmation, source"]
    #[doc = r" mismatch, unsupported purpose resolution, or any ordinary channel fact"]
    #[doc = r" validation failure."]
    pub fn try_new_node_wallet_dual_funding(
        transaction: ResolvedBitcoinTransaction,
        inputs: Vec<InputDisposition>,
        outputs: Vec<OutputDisposition>,
        fee_allocations: Vec<FeeAllocation>,
        node_time: NodeWalletFundingTime,
        wallet: ConnectionId,
    ) -> Result<Self, LifecycleFactsError> {
        check_node_wallet(&transaction, node_time)?;
        Self::try_new_with_purpose_policy(
            transaction,
            inputs,
            outputs,
            fee_allocations,
            PurposePolicy::NodeWalletDualFunder(wallet),
        )
    }

    fn try_new_with_purpose_policy(
        transaction: ResolvedBitcoinTransaction,
        mut inputs: Vec<InputDisposition>,
        mut outputs: Vec<OutputDisposition>,
        fee_allocations: Vec<FeeAllocation>,
        policy: PurposePolicy,
    ) -> Result<Self, LifecycleFactsError> {
        inputs.sort_by_key(|input| input.previous_output);
        outputs.sort_by_key(|output| output.vout);
        validate_input_dispositions(&transaction, &inputs, policy)?;
        validate_output_dispositions(&transaction, &outputs, policy)?;
        validate_fee_allocations(&fee_allocations)?;
        let fee_allocations = normalize_fee_allocations(fee_allocations)?;
        validate_fee_sources(&transaction, &inputs, &fee_allocations)?;

        let fee_sats = transaction_fee(&transaction)?;
        if let Some(actual_fee_sats) = fee_sats {
            let allocated_msats = checked_sum(
                fee_allocations
                    .iter()
                    .map(|allocation| allocation.amount_msats),
                "fee allocations",
            )?;
            let actual_fee_msats =
                actual_fee_sats
                    .checked_mul(1_000)
                    .ok_or(LifecycleFactsError::AmountOverflow {
                        calculation: "transaction fee millisatoshis",
                    })?;
            if allocated_msats != actual_fee_msats {
                return Err(LifecycleFactsError::FeeAllocationMismatch {
                    fee_msats: actual_fee_msats,
                    allocated_msats,
                });
            }
        }

        Ok(Self {
            transaction,
            inputs,
            outputs,
            fee_allocations,
            fee_sats,
        })
    }

    #[doc = r" Returns the actual transaction identifier."]
    #[must_use]
    pub const fn txid(&self) -> Txid {
        self.transaction.txid()
    }

    #[doc = r" Returns the caller-supplied active-chain timestamp, if confirmed."]
    #[must_use]
    pub fn timestamp(&self) -> Option<Timestamp> {
        self.transaction
            .confirmation()
            .map(crate::bitcoin::Confirmation::timestamp)
    }

    #[doc = r" Returns the reconciled Bitcoin transaction."]
    #[must_use]
    pub const fn transaction(&self) -> &ResolvedBitcoinTransaction {
        &self.transaction
    }

    #[doc = r" Returns exhaustive input dispositions in outpoint order."]
    #[must_use]
    pub fn inputs(&self) -> &[InputDisposition] {
        &self.inputs
    }

    #[doc = r" Returns exhaustive output dispositions in output-index order."]
    #[must_use]
    pub fn outputs(&self) -> &[OutputDisposition] {
        &self.outputs
    }

    pub(crate) fn outputs_with_facts(
        &self,
    ) -> impl Iterator<Item = (&OutputDisposition, &crate::bitcoin::OutputFact)> {
        self.outputs.iter().zip(self.transaction.outputs())
    }

    #[doc = r" Returns the validated output disposition and fact for an exact output index."]
    pub(crate) fn output_fact(
        &self,
        vout: u32,
    ) -> Option<(&OutputDisposition, &crate::bitcoin::OutputFact)> {
        self.outputs_with_facts()
            .find(|(output, fact)| output.vout == vout && fact.vout() == vout)
    }

    #[doc = r" Returns exact miner-fee shares."]
    #[must_use]
    pub fn fee_allocations(&self) -> &[FeeAllocation] {
        &self.fee_allocations
    }

    #[doc = r" Returns the actual transaction fee when all previous-output values are known."]
    #[must_use]
    pub const fn fee_sats(&self) -> Option<u64> {
        self.fee_sats
    }
}
pub(super) fn normalize_fee_allocations(
    allocations: Vec<FeeAllocation>,
) -> Result<Vec<FeeAllocation>, LifecycleFactsError> {
    let mut totals = BTreeMap::<(FeeSource, FeeTreatment), u64>::new();
    for allocation in allocations {
        let total = totals
            .entry((allocation.source, allocation.treatment))
            .or_default();
        *total = total.checked_add(allocation.amount_msats).ok_or(
            LifecycleFactsError::AmountOverflow {
                calculation: "canonical fee allocations",
            },
        )?;
    }
    Ok(totals
        .into_iter()
        .map(|((source, treatment), amount_msats)| FeeAllocation {
            source,
            treatment,
            amount_msats,
        })
        .collect())
}
#[doc = r" One side's funding contribution and initial balance."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FundingParty {
    #[doc = r" Stable channel side."]
    pub side: PartySide,
    #[doc = r" Accounting-scope ownership and wallet identities."]
    pub party: ChannelParty,
    #[doc = r" Exact whole-satoshi contribution to the funding output."]
    pub contribution_sats: u64,
    #[doc = r" Initial balance owned by this side after all opening pushes."]
    pub opening_balance_msats: u64,
}
#[doc = r" How an opening push is accounted when it crosses the ownership boundary."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushTreatment {
    #[doc = r" Principal transferred to or from a counterparty, including payment for"]
    #[doc = r" goods or services. The caller selects its account classification."]
    Counterparty,
    #[doc = r" Consideration paid for inbound or outbound liquidity."]
    LiquidityFee,
}
#[doc = r" One exact initial balance transfer between the two channel sides."]
#[doc = r""]
#[doc = r" This is a normalized accounting allocation, not an assertion that a protocol"]
#[doc = r" message supports arbitrary push directions. Protocol composition must bind"]
#[doc = r" v1 allocations to its sole funder's exact `push_msat`; standard v2 opening"]
#[doc = r" has no push. Splitting one protocol push among treatments retains its amount."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpeningPush {
    #[doc = r" Side whose initial balance is reduced."]
    pub from: PartySide,
    #[doc = r" Side whose initial balance is increased."]
    pub to: PartySide,
    #[doc = r" Exact off-chain amount."]
    pub amount_msats: u64,
    #[doc = r" Treatment if the push crosses the accounting ownership boundary."]
    pub treatment: PushTreatment,
}
#[doc = r" One funding output in a possibly multi-channel funding transaction."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundingChannel {
    #[doc = r" Stable channel identity."]
    pub channel_id: ChannelId,
    #[doc = r" Exact funding output."]
    pub funding_outpoint: OutPoint,
    #[doc = r" Funding output capacity."]
    pub capacity_sats: u64,
    #[doc = r" Both protocol sides, exactly once each."]
    pub parties: Vec<FundingParty>,
    #[doc = r" Opening pushes whose net effect explains initial balances."]
    pub pushes: Vec<OpeningPush>,
}

fn check_node_wallet(
    transaction: &ResolvedBitcoinTransaction,
    node_time: NodeWalletFundingTime,
) -> Result<(), LifecycleFactsError> {
    if transaction.confirmation().is_some() {
        return Err(LifecycleFactsError::NodeWalletHasGenericConfirmation);
    }
    if !transaction
        .sources()
        .contains(&node_time.source_connection())
    {
        return Err(LifecycleFactsError::NodeWalletSourceMismatch {
            node_connection: node_time.source_connection(),
        });
    }
    Ok(())
}
