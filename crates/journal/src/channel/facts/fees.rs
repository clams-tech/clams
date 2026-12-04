#![doc = "Lifecycle fact errors and validation of channel fee sources and claim fee totals."]
use super::{
    BTreeMap, ClaimAccounting, ConnectionId, Error, FeeAllocation, FeeSource, InputDisposition,
    InputRole, OutPoint, ResolvedBitcoinTransaction, checked_sum,
};

#[doc = r" Invalid or contradictory lifecycle facts."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LifecycleFactsError {
    #[doc = r" Node-wallet facts cannot be combined with a generic chain confirmation."]
    #[error("node-wallet channel facts cannot contain a generic confirmation")]
    NodeWalletHasGenericConfirmation,
    #[doc = r" The node supplying the reported transaction time is not a transaction source."]
    #[error("node-wallet source {node_connection} is not a transaction observation source")]
    NodeWalletSourceMismatch {
        #[doc = r" Node connection whose retained transaction row supplied the time."]
        node_connection: ConnectionId,
    },
    #[doc = r" Dispositions do not cover the same number of transaction inputs."]
    #[error("expected {expected} input dispositions, found {actual}")]
    InputDispositionCount {
        #[doc = r" Number of inputs in the transaction."]
        expected: usize,
        #[doc = r" Number of supplied dispositions."]
        actual: usize,
    },
    #[doc = r" A disposition refers to the wrong input at a canonical position."]
    #[error("expected input disposition for {expected}, found {actual}")]
    InputDispositionMismatch {
        #[doc = r" Previous output at this canonical input position."]
        expected: OutPoint,
        #[doc = r" Previous output named by the disposition."]
        actual: OutPoint,
    },
    #[doc = r" Dispositions do not cover the same number of transaction outputs."]
    #[error("expected {expected} output dispositions, found {actual}")]
    OutputDispositionCount {
        #[doc = r" Number of outputs in the transaction."]
        expected: usize,
        #[doc = r" Number of supplied dispositions."]
        actual: usize,
    },
    #[doc = r" A disposition refers to the wrong output index at a canonical position."]
    #[error("expected output disposition for vout {expected}, found {actual}")]
    OutputDispositionMismatch {
        #[doc = r" Output index at this canonical position."]
        expected: u32,
        #[doc = r" Output index named by the disposition."]
        actual: u32,
    },
    #[doc = r" The channel role disagrees with the orthogonal specialization marker"]
    #[doc = r" consumed by the ordinary Bitcoin planner."]
    #[error("{location} channel role disagrees with Bitcoin purpose evidence")]
    PurposeMismatch {
        #[doc = r" Human-readable input or output reference."]
        location: String,
    },
    #[doc = r" A wallet disposition contradicts reconciled wallet ownership."]
    #[error("{location} wallet {role_wallet} contradicts transaction ownership")]
    WalletOwnershipMismatch {
        #[doc = r" Human-readable input or output reference."]
        location: String,
        #[doc = r" Wallet asserted by the channel disposition."]
        role_wallet: ConnectionId,
    },
    #[doc = r" An externally scoped disposition contradicts owned transaction evidence."]
    #[error("{location} is marked external but transaction evidence says it is owned")]
    ExternalOwnershipMismatch {
        #[doc = r" Human-readable input or output reference."]
        location: String,
    },
    #[doc = r" A fee share has no value."]
    #[error("fee allocation at index {index} must be positive")]
    ZeroFeeAllocation {
        #[doc = r" Position of the zero-valued allocation."]
        index: usize,
    },
    #[doc = r" Adding exact monetary facts overflowed."]
    #[error("amount overflow while calculating {calculation}")]
    AmountOverflow {
        #[doc = r" Monetary calculation that exceeded the supported range."]
        calculation: &'static str,
    },
    #[doc = r" Actual outputs exceed completely known inputs."]
    #[error("transaction outputs {outputs_sats} sats exceed inputs {inputs_sats} sats")]
    OutputsExceedInputs {
        #[doc = r" Sum of all known previous outputs."]
        inputs_sats: u64,
        #[doc = r" Sum of all transaction outputs."]
        outputs_sats: u64,
    },
    #[doc = r" Exact fee shares do not conserve the actual transaction fee."]
    #[error(
        "fee allocations total {allocated_msats} msats but actual transaction fee is {fee_msats} msats"
    )]
    FeeAllocationMismatch {
        #[doc = r" Actual transaction fee in millisatoshis."]
        fee_msats: u64,
        #[doc = r" Sum of explicit fee allocations in millisatoshis."]
        allocated_msats: u64,
    },
    #[doc = r" A claim fee names no matching claim or penalty input."]
    #[error("claim fee source {previous_output} does not match a transaction input")]
    ClaimFeeSourceMismatch {
        #[doc = r" Exact outpoint named by the fee allocation."]
        previous_output: OutPoint,
    },
    #[doc = r" Fee shares charged to one claim exceed that exact claim input."]
    #[error(
        "claim fee allocations for {previous_output} total {allocated_msats} msats but the input is {input_msats} msats"
    )]
    ClaimFeeAllocationExceedsInput {
        #[doc = r" Exact claim outpoint charged."]
        previous_output: OutPoint,
        #[doc = r" Proven value of the claim input."]
        input_msats: u64,
        #[doc = r" Sum of fee shares naming this claim input."]
        allocated_msats: u64,
    },
    #[doc = r" A wallet fee source names a wallet with no transaction input."]
    #[error("wallet fee source {wallet} does not match a transaction input")]
    WalletFeeSourceMissingInput {
        #[doc = r" Wallet named by the fee allocation."]
        wallet: ConnectionId,
    },
    #[doc = r" Fee shares charged to one wallet exceed all of that wallet's exact"]
    #[doc = r" transaction inputs."]
    #[error(
        "wallet fee allocations for {wallet} total {allocated_msats} msats but its inputs total {input_msats} msats"
    )]
    WalletFeeAllocationExceedsInputs {
        #[doc = r" Wallet charged by the allocations."]
        wallet: ConnectionId,
        #[doc = r" Proven total of the wallet's transaction inputs."]
        input_msats: u64,
        #[doc = r" Sum of fee shares naming this wallet."]
        allocated_msats: u64,
    },
    #[doc = r" An aggregate resolution fee has mixed sources or unsupported custody."]
    #[error(
        "aggregate resolution fee for {owner} requires recognized same-owner claims without overlapping fee sources"
    )]
    InvalidResolutionFeeOwner {
        #[doc = r" Economic owner asserted by the aggregate fee."]
        owner: ConnectionId,
    },
    #[doc = r" Aggregate fees exceed this owner's recognized claim inputs."]
    #[error(
        "aggregate claim fees for {owner} total {allocated_msats} msats but claims total {input_msats} msats"
    )]
    ClaimOwnerFeeExceedsInputs {
        #[doc = r" Owner of the consumed claims."]
        owner: ConnectionId,
        #[doc = r" Total recognized claim value."]
        input_msats: u64,
        #[doc = r" Total aggregate fee charged to the claims."]
        allocated_msats: u64,
    },
    #[doc = r" Claim accounting state contradicts its kind, settlement link, or"]
    #[doc = r" transaction direction."]
    #[error("{location} has invalid claim accounting state")]
    InvalidClaimAccounting {
        #[doc = r" Human-readable input or output reference."]
        location: String,
    },
}
pub(super) fn validate_fee_sources(
    transaction: &ResolvedBitcoinTransaction,
    inputs: &[InputDisposition],
    allocations: &[FeeAllocation],
) -> Result<(), LifecycleFactsError> {
    super::claim_owner_fee::validate_claim_owner(transaction, inputs, allocations)?;
    let mut claim_totals = BTreeMap::<OutPoint, u64>::new();
    let mut wallet_totals = BTreeMap::<ConnectionId, u64>::new();
    for allocation in allocations {
        match &allocation.source {
            FeeSource::Claim {
                channel_id,
                owner,
                previous_output,
            } => {
                let matches_input = inputs.iter().any(|input| {
                    input.previous_output == *previous_output
                        && matches!(
                            &input.role,
                            InputRole::Claim {
                                channel_id: input_channel,
                                owner: input_owner,
                                accounting: ClaimAccounting::Recognized,
                                ..
                            } | InputRole::Penalty {
                                channel_id: input_channel,
                                beneficiary: input_owner,
                                ..
                            } if input_channel == channel_id && input_owner == owner
                        )
                });
                if !matches_input {
                    return Err(LifecycleFactsError::ClaimFeeSourceMismatch {
                        previous_output: *previous_output,
                    });
                }
                let total = claim_totals.entry(*previous_output).or_default();
                *total = total.checked_add(allocation.amount_msats).ok_or(
                    LifecycleFactsError::AmountOverflow {
                        calculation: "claim fee allocations",
                    },
                )?;
            }
            FeeSource::Wallet(wallet) => {
                if !inputs
                    .iter()
                    .any(|input| input.role == InputRole::Wallet(*wallet))
                {
                    return Err(LifecycleFactsError::WalletFeeSourceMissingInput {
                        wallet: *wallet,
                    });
                }
                let total = wallet_totals.entry(*wallet).or_default();
                *total = total.checked_add(allocation.amount_msats).ok_or(
                    LifecycleFactsError::AmountOverflow {
                        calculation: "wallet fee allocations",
                    },
                )?;
            }
            FeeSource::Lightning { .. }
            | FeeSource::ClaimOwner(_)
            | FeeSource::External
            | FeeSource::Unknown => {}
        }
    }
    validate_claim_fee_totals(transaction, claim_totals)?;
    for (wallet, allocated_msats) in wallet_totals {
        let amounts = transaction
            .inputs()
            .iter()
            .zip(inputs)
            .filter(|(_, disposition)| disposition.role == InputRole::Wallet(wallet))
            .map(|(fact, _)| fact.amount_sats())
            .collect::<Option<Vec<_>>>();
        let Some(amounts) = amounts else {
            continue;
        };
        let wallet_input_sats = checked_sum(amounts, "wallet fee source inputs")?;
        let maximum_fee_msats =
            wallet_input_sats
                .checked_mul(1_000)
                .ok_or(LifecycleFactsError::AmountOverflow {
                    calculation: "wallet input millisatoshis",
                })?;
        if allocated_msats > maximum_fee_msats {
            return Err(LifecycleFactsError::WalletFeeAllocationExceedsInputs {
                wallet,
                input_msats: maximum_fee_msats,
                allocated_msats,
            });
        }
    }
    Ok(())
}

fn validate_claim_fee_totals(
    transaction: &ResolvedBitcoinTransaction,
    claim_totals: BTreeMap<OutPoint, u64>,
) -> Result<(), LifecycleFactsError> {
    for (previous_output, allocated_msats) in claim_totals {
        let Some(claim_value_sats) = transaction
            .inputs()
            .iter()
            .find(|input| input.previous_output() == previous_output)
            .and_then(crate::bitcoin::InputFact::amount_sats)
        else {
            continue;
        };
        let maximum_fee_msats =
            claim_value_sats
                .checked_mul(1_000)
                .ok_or(LifecycleFactsError::AmountOverflow {
                    calculation: "claim input millisatoshis",
                })?;
        if allocated_msats > maximum_fee_msats {
            return Err(LifecycleFactsError::ClaimFeeAllocationExceedsInput {
                previous_output,
                input_msats: maximum_fee_msats,
                allocated_msats,
            });
        }
    }
    Ok(())
}
