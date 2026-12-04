#![doc = "Bitcoin transaction planning entry point with its outcome, skip, review and error types."]
use super::{
    AssetId, BTreeSet, ConnectionId, Error, IdError, InputPurpose, JournalPlan, OutPoint,
    OutputPurpose, Ownership, ResolvedBitcoinTransaction, SpecializedPurpose, plan_allocated,
    plan_ordinary_spend, plan_receive,
};

#[doc = r" The result of attempting to plan one reconciled Bitcoin transaction."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanOutcome {
    #[doc = r" The transaction produced an account-independent journal plan."]
    Planned(JournalPlan),
    #[doc = r" The transaction has no non-zero value owned by a wallet in scope."]
    Skipped(SkipReason),
    #[doc = r" Available facts are insufficient or require a different planner."]
    NeedsReview(ReviewReason),
}
#[doc = r" A reason that a reconciled transaction intentionally produced no journal."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SkipReason {
    #[doc = r" No non-zero input or output value is owned by a wallet in scope."]
    NoWalletValue,
}
#[doc = r" A fact that prevents safe automatic Bitcoin journal planning."]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ReviewReason {
    #[doc = r" Whole-transaction ordinary flow bounds were exceeded before retention."]
    OrdinaryFlowLimitExceeded,
    #[doc = r" Coinbase rewards need an explicit mining lot policy."]
    CoinbaseFlowUnsupported,
    #[doc = r" Collaborative allocation is outside the single-sender ordinary flow API."]
    CollaborativeFlowUnsupported,
    #[doc = r" Ownership is unknown for an economically relevant input."]
    UnknownInputOwnership {
        #[doc = r" The input whose ownership remains unknown."]
        previous_output: OutPoint,
    },
    #[doc = r" Ownership is unknown for an economically relevant output."]
    UnknownOutputOwnership {
        #[doc = r" The output index whose ownership remains unknown."]
        vout: u32,
    },
    #[doc = r" The input's ordinary-versus-specialized purpose is unknown."]
    UnknownInputPurpose {
        #[doc = r" The unresolved input."]
        previous_output: OutPoint,
    },
    #[doc = r" The output's ordinary-versus-specialized purpose is unknown."]
    UnknownOutputPurpose {
        #[doc = r" The unresolved output."]
        vout: u32,
    },
    #[doc = r" Proven channel values must be handled by the specialized channel planner."]
    SpecializedTransaction {
        #[doc = r" Distinct specialized purposes in canonical order."]
        purposes: Vec<SpecializedPurpose>,
    },
    #[doc = r" A transaction involving an in-scope wallet is not confirmed."]
    Unconfirmed,
    #[doc = r" An owned input has no known value."]
    MissingOwnedInputAmount {
        #[doc = r" The owned input whose value is missing."]
        previous_output: OutPoint,
    },
    #[doc = r" An outside-scope input co-funds a wallet transaction without allocation."]
    ExternalCoInput {
        #[doc = r" The outside-scope input."]
        previous_output: OutPoint,
    },
    #[doc = r" More than one in-scope wallet funds the transaction without allocation."]
    MultipleInputOwners {
        #[doc = r" Distinct input owners in canonical connection-ID order."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_ids"
        )]
        owners: Vec<ConnectionId>,
    },
    #[doc = r" Outputs exceed inputs, so a nonnegative miner fee cannot be established."]
    OutputsExceedInputs {
        #[doc = r" Sum of every input value in satoshis."]
        total_inputs_sats: u64,
        #[doc = r" Sum of every output value in satoshis."]
        total_outputs_sats: u64,
    },
}
#[doc = r" A failure to construct validated identifiers or total exact amounts."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum PlanError {
    #[doc = r" The stable journal identifier could not be represented by the ledger."]
    #[error("could not construct Bitcoin journal id: {source}")]
    JournalId {
        #[doc = r" Ledger identifier validation error."]
        #[source]
        source: IdError,
    },
    #[doc = r" A stable posting-line identifier could not be represented by the ledger."]
    #[error("could not construct Bitcoin posting line id `{value}`: {source}")]
    LineId {
        #[doc = r" Attempted stable line identifier."]
        value: String,
        #[doc = r" Ledger identifier validation error."]
        #[source]
        source: IdError,
    },
    #[doc = r" The derived collaborative allocation failed validation."]
    #[error("derived collaborative allocation is invalid: {0}")]
    Allocation(#[from] crate::bitcoin::FactsError),
    #[doc = r" A sum of validated satoshi values overflowed its integer representation."]
    #[error("Bitcoin amount overflow while calculating {calculation}")]
    AmountOverflow {
        #[doc = r" The calculation that exceeded `u64`."]
        calculation: &'static str,
    },
}
#[doc = r" Plans one reconciled Bitcoin transaction without choosing account IDs."]
#[doc = r""]
#[doc = r" Only transaction-bound, confirmed evidence is posted. Coinbase rewards are"]
#[doc = r" recognized as mining income. A single-owner ordinary spend derives the"]
#[doc = r" objective miner fee when every input belongs to that owner, or derives a"]
#[doc = r" neutral conserving [`crate::bitcoin::CollaborativeAllocation`] when it"]
#[doc = r" co-funds with a fully-known external cohort, so a single-wallet payjoin or"]
#[doc = r" coinjoin with complete inputs posts without a hand-written allocation. A"]
#[doc = r" movement funded by more than one in-scope wallet, or with any input whose"]
#[doc = r" amount is not yet known, still requires an exact"]
#[doc = r" [`crate::bitcoin::CollaborativeAllocation`] or stays in review; the planner"]
#[doc = r" never assigns an incomplete-input residual to a local wallet. Zero-value"]
#[doc = r" unknown outputs do not affect completeness and are ignored."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`PlanError`] if exact totals overflow or deterministic ledger"]
#[doc = r" identifiers cannot be constructed."]
pub fn plan_bitcoin_transaction(
    transaction: &ResolvedBitcoinTransaction,
    asset: AssetId,
) -> Result<PlanOutcome, PlanError> {
    if let Some(reason) = specialized_or_unknown_purpose(transaction) {
        return Ok(PlanOutcome::NeedsReview(reason));
    }
    if let Some(reason) = first_missing_owned_input_amount(transaction) {
        return Ok(PlanOutcome::NeedsReview(reason));
    }
    if let Some(reason) = first_unknown_ownership(transaction) {
        return Ok(PlanOutcome::NeedsReview(reason));
    }
    let has_owned_input = transaction.inputs().iter().any(|input| {
        input.amount_sats().is_some_and(|value| value > 0)
            && matches!(input.ownership(), Ownership::Owned(_))
    });
    let has_positive_owned_output = transaction.outputs().iter().any(|output| {
        output.amount_sats() > 0
            && output.purpose() != OutputPurpose::Burn
            && matches!(output.ownership(), Ownership::Owned(_))
    });
    if !has_owned_input && !has_positive_owned_output {
        return Ok(PlanOutcome::Skipped(SkipReason::NoWalletValue));
    }
    if transaction.confirmation().is_none() {
        return Ok(PlanOutcome::NeedsReview(ReviewReason::Unconfirmed));
    }
    if transaction.provenance().is_coinbase() {
        return plan_coinbase(transaction, asset);
    }
    if let Some(allocation) = transaction.allocation() {
        return plan_allocated(transaction, asset, allocation);
    }
    if has_owned_input {
        plan_ordinary_spend(transaction, asset)
    } else {
        plan_receive(transaction, asset, crate::BitcoinActivityKind::Receive)
    }
}
pub(super) fn specialized_or_unknown_purpose(
    transaction: &ResolvedBitcoinTransaction,
) -> Option<ReviewReason> {
    let purposes = transaction
        .inputs()
        .iter()
        .filter_map(|input| match input.purpose() {
            InputPurpose::Specialized(purpose) => Some(purpose),
            InputPurpose::Ordinary | InputPurpose::Unknown => None,
        })
        .chain(
            transaction
                .outputs()
                .iter()
                .filter_map(|output| match output.purpose() {
                    OutputPurpose::Specialized(purpose) => Some(purpose),
                    OutputPurpose::Ordinary | OutputPurpose::Unknown | OutputPurpose::Burn => None,
                }),
        )
        .collect::<BTreeSet<_>>();
    if !purposes.is_empty() {
        return Some(ReviewReason::SpecializedTransaction {
            purposes: purposes.into_iter().collect(),
        });
    }
    if let Some(input) = transaction.inputs().iter().find(|input| {
        input.amount_sats().is_some_and(|value| value > 0)
            && input.purpose() == InputPurpose::Unknown
    }) {
        return Some(ReviewReason::UnknownInputPurpose {
            previous_output: input.previous_output(),
        });
    }
    transaction
        .outputs()
        .iter()
        .find(|output| output.amount_sats() > 0 && output.purpose() == OutputPurpose::Unknown)
        .map(|output| ReviewReason::UnknownOutputPurpose {
            vout: output.vout(),
        })
}
pub(super) fn first_unknown_ownership(
    transaction: &ResolvedBitcoinTransaction,
) -> Option<ReviewReason> {
    if let Some(input) = transaction.inputs().iter().find(|input| {
        input.amount_sats().is_some_and(|value| value > 0)
            && input.ownership() == Ownership::Unknown
    }) {
        return Some(ReviewReason::UnknownInputOwnership {
            previous_output: input.previous_output(),
        });
    }
    transaction
        .outputs()
        .iter()
        .find(|output| output.amount_sats() > 0 && output.ownership() == Ownership::Unknown)
        .map(|output| ReviewReason::UnknownOutputOwnership {
            vout: output.vout(),
        })
}
pub(super) fn first_missing_owned_input_amount(
    transaction: &ResolvedBitcoinTransaction,
) -> Option<ReviewReason> {
    transaction.inputs().iter().find_map(|input| {
        if matches!(input.ownership(), Ownership::Owned(_)) && input.amount_sats().is_none() {
            Some(ReviewReason::MissingOwnedInputAmount {
                previous_output: input.previous_output(),
            })
        } else {
            None
        }
    })
}

pub(super) fn plan_coinbase(
    transaction: &ResolvedBitcoinTransaction,
    asset: AssetId,
) -> Result<PlanOutcome, PlanError> {
    plan_receive(transaction, asset, crate::BitcoinActivityKind::Mining)
}
