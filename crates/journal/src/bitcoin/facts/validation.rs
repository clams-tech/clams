#![doc = "Validation errors and checks for Bitcoin transaction observations."]
use super::{
    BitcoinAmount, ConnectionId, Error, InputFact, OutPoint, Ownership, OwnershipScope, Script,
    SpecializedPurpose, TransactionObservation, TransactionProvenance, Txid, checked_add,
};

impl TransactionObservation {
    #[doc = r" Returns transaction provenance retained for replay decisions."]
    #[must_use]
    pub const fn provenance(&self) -> TransactionProvenance {
        self.provenance
    }
}
#[doc = r" A structural, scope, binding, or monetary failure in Bitcoin facts."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum FactsError {
    #[doc = r" A transaction contains no inputs."]
    #[error("transaction must contain at least one input")]
    EmptyInputs,
    #[doc = r" A transaction contains no outputs."]
    #[error("transaction must contain at least one output")]
    EmptyOutputs,
    #[doc = r" An ordinary input cannot use the null coinbase outpoint."]
    #[error("use TransactionObservation::from_transaction for coinbase evidence")]
    CoinbaseInput,
    #[doc = r" Coinbase evidence incorrectly supplied previous transactions."]
    #[error("coinbase transaction must not contain prevout evidence")]
    CoinbaseHasPrevoutEvidence,
    #[doc = r" Two inputs spend the same previous output."]
    #[error("duplicate input previous output {previous_output}")]
    DuplicateInput {
        #[doc = r" The repeated previous output."]
        previous_output: OutPoint,
    },
    #[doc = r" The ownership scope is empty."]
    #[error("ownership scope must contain at least one wallet connection")]
    EmptyOwnershipScope,
    #[doc = r" The ownership scope repeats a connection identifier."]
    #[error("ownership scope repeats connection {connection}")]
    DuplicateScopeConnection {
        #[doc = r" The repeated connection."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        connection: ConnectionId,
    },
    #[doc = r" The observation source is absent from its declared complete scope."]
    #[error("observation source {observation_source} is outside its ownership scope")]
    SourceOutsideOwnershipScope {
        #[doc = r" The source connection."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        observation_source: ConnectionId,
    },
    #[doc = r" An owned assertion names a connection outside the declared scope."]
    #[error("ownership assertion names connection {owner} outside the ownership scope")]
    OwnerOutsideOwnershipScope {
        #[doc = r" The asserted owner."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        owner: ConnectionId,
    },
    #[doc = r" A supplied previous transaction has the wrong transaction ID."]
    #[error("prevout transaction id mismatch: expected {expected}, got {actual}")]
    PrevoutTransactionIdMismatch {
        #[doc = r" The ID referenced by the spending input."]
        expected: Txid,
        #[doc = r" The ID derived from the supplied previous transaction."]
        actual: Txid,
    },
    #[doc = r" A supplied previous output index does not exist."]
    #[error(
        "prevout {previous_output} is outside previous transaction output count {output_count}"
    )]
    PrevoutIndexOutOfBounds {
        #[doc = r" The invalid previous output."]
        previous_output: OutPoint,
        #[doc = r" The supplied previous transaction's output count."]
        output_count: usize,
    },
    #[doc = r" Previous-output bindings do not exactly match the spending transaction."]
    #[error("prevout evidence does not exactly match transaction inputs")]
    PrevoutShapeMismatch,
    #[doc = r" Output evidence does not have the transaction's exact output count."]
    #[error("expected {expected} output evidence items, got {actual}")]
    OutputEvidenceCountMismatch {
        #[doc = r" Transaction output count."]
        expected: usize,
        #[doc = r" Supplied evidence count."]
        actual: usize,
    },
    #[doc = r" Output indices are not contiguous and complete."]
    #[error("expected output index {expected_vout}, found {actual_vout}")]
    InvalidOutputSequence {
        #[doc = r" Required index."]
        expected_vout: u32,
        #[doc = r" Supplied index."]
        actual_vout: u32,
    },
    #[doc = r" The output count does not fit Bitcoin's output-index type."]
    #[error("output count exceeds the u32 output-index range")]
    OutputCountExceedsIndexRange,
    #[doc = r" A transaction index or count did not fit its addressing type."]
    #[error(transparent)]
    Index(#[from] crate::IndexConversionError),
    #[doc = r" A spendable output was asserted to be a burn."]
    #[error("output {vout} is spendable and cannot be marked as a proven burn")]
    SpendableOutputMarkedBurn {
        #[doc = r" The output index."]
        vout: u32,
    },
    #[doc = r" An unspendable output was simultaneously asserted to be wallet-owned."]
    #[error("burn output {vout} cannot be owned by a wallet")]
    BurnOutputMarkedOwned {
        #[doc = r" The output index."]
        vout: u32,
    },
    #[doc = r" A provably unspendable output was inconsistently marked as a channel value."]
    #[error("provably unspendable output {vout} cannot have specialized purpose {}", .purpose.as_str())]
    ProvenBurnMarkedSpecialized {
        #[doc = r" The output index."]
        vout: u32,
        #[doc = r" The incompatible purpose."]
        purpose: SpecializedPurpose,
    },
    #[doc = r" A known input value exceeds Bitcoin's monetary cap."]
    #[error("input {previous_output} value {amount_sats} sats exceeds Bitcoin maximum")]
    InputAmountExceedsMaximum {
        #[doc = r" The input."]
        previous_output: OutPoint,
        #[doc = r" Its invalid value."]
        amount_sats: u64,
    },
    #[doc = r" An output value exceeds Bitcoin's monetary cap."]
    #[error("output {vout} value {amount_sats} sats exceeds Bitcoin maximum")]
    OutputAmountExceedsMaximum {
        #[doc = r" The output index."]
        vout: u32,
        #[doc = r" Its invalid value."]
        amount_sats: u64,
    },
    #[doc = r" An exact amount sum overflowed `u64`."]
    #[error("Bitcoin amount overflow while calculating {calculation}")]
    AmountOverflow {
        #[doc = r" The failed calculation."]
        calculation: String,
    },
    #[doc = r" An exact total exceeds Bitcoin's monetary cap."]
    #[error("{calculation} exceeds Bitcoin's monetary cap")]
    TotalExceedsMaximum {
        #[doc = r" The failed calculation."]
        calculation: String,
    },
    #[doc = r" Outputs exceed their bound inputs."]
    #[error("transaction outputs {total_outputs_sats} exceed inputs {total_inputs_sats} sats")]
    OutputsExceedInputs {
        #[doc = r" Bound input total."]
        total_inputs_sats: u64,
        #[doc = r" Transaction output total."]
        total_outputs_sats: u64,
    },
    #[doc = r" A collaborative allocation repeats a local owner."]
    #[error("collaborative allocation repeats owner {owner}")]
    DuplicateAllocationOwner {
        #[doc = r" The repeated owner."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        owner: ConnectionId,
    },
    #[doc = r" A collaborative allocation repeats one directed internal transfer edge."]
    #[error("collaborative allocation repeats internal transfer {from} -> {to}")]
    DuplicateInternalAllocation {
        #[doc = r" Wallet supplying the transfer."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        from: ConnectionId,
        #[doc = r" Wallet receiving the transfer."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        to: ConnectionId,
    },
    #[doc = r" An internal transfer names the same wallet on both sides."]
    #[error("internal transfer cannot send from wallet {owner} to itself")]
    InternalAllocationSelfTransfer {
        #[doc = r" Repeated source and destination wallet."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        owner: ConnectionId,
    },
    #[doc = r" An explicit internal transfer has no value."]
    #[error("internal transfer {from} -> {to} must be nonzero")]
    ZeroInternalAllocation {
        #[doc = r" Wallet supplying the transfer."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        from: ConnectionId,
        #[doc = r" Wallet receiving the transfer."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        to: ConnectionId,
    },
    #[doc = r" A collaborative allocation is present for a coinbase transaction."]
    #[error("coinbase transactions cannot have collaborative allocations")]
    CoinbaseAllocation,
    #[doc = r" The allocation owner set does not cover every participating in-scope owner."]
    #[error("collaborative allocation owners do not match participating wallet owners")]
    AllocationOwnerSetMismatch,
    #[doc = r" An internal transfer endpoint is not a participating in-scope owner."]
    #[error("collaborative internal transfer names a non-participating wallet owner")]
    InternalAllocationOwnerMismatch,
    #[doc = r" Allocated principal is not reciprocal across the ownership boundary."]
    #[error("collaborative principal allocation does not reconcile across ownership scope")]
    AllocationPrincipalMismatch,
    #[doc = r" An ownership cohort does not conserve its bound inputs, outputs, and allocation."]
    #[error("collaborative allocation does not conserve value for {cohort}")]
    AllocationDoesNotConserve {
        #[doc = r" `local` or `outside`."]
        cohort: String,
    },
    #[doc = r" One wallet's allocation does not conserve its own inputs and outputs."]
    #[error("collaborative allocation does not conserve value for wallet {owner}")]
    WalletAllocationDoesNotConserve {
        #[doc = r" Wallet whose explicit allocation is inconsistent."]
        #[serde(
            serialize_with = "crate::id_serde::text",
            deserialize_with = "crate::id_serde::connection_id"
        )]
        owner: ConnectionId,
    },
    #[doc = r" Fee allocations do not equal the objective transaction fee."]
    #[error("collaborative fee allocations do not equal objective transaction fee")]
    AllocationFeeMismatch,
    #[doc = r" Burn allocations do not equal proven unspendable output value."]
    #[error("collaborative burn allocations do not equal proven burn outputs")]
    AllocationBurnMismatch,
}
pub(super) fn validate_ownership(
    ownership: Ownership,
    scope: &OwnershipScope,
) -> Result<(), FactsError> {
    match ownership {
        Ownership::Owned(owner) if !scope.contains(owner) => {
            Err(FactsError::OwnerOutsideOwnershipScope { owner })
        }
        Ownership::Owned(_) | Ownership::OutsideScope | Ownership::Unknown => Ok(()),
    }
}
#[doc = r" Returns whether the conservative script check used by journal validation"]
#[doc = r" proves an output unspendable."]
#[doc = r""]
#[doc = r" A false result does not prove spendability. Dust, address conversion failure,"]
#[doc = r" and economic assumptions are not burn evidence. Normalizers may use this"]
#[doc = r" same check to avoid reporting missing purpose or ownership for proven burns;"]
#[doc = r" transaction validation still rejects contradictory owned or specialized claims."]
#[must_use]
pub fn is_proven_burn(script: &Script) -> bool {
    use bitcoin::opcodes::{Class, ClassifyContext, Opcode};

    script.as_bytes().first().is_some_and(|byte| {
        matches!(
            Opcode::from(*byte).classify(ClassifyContext::Legacy),
            Class::ReturnOp | Class::IllegalOp
        )
    })
}
pub(in super::super) fn validate_inputs(inputs: &[InputFact]) -> Result<(), FactsError> {
    let maximum = BitcoinAmount::MAX_MONEY.to_sat();
    let mut total = 0_u64;
    let mut previous_output = None;
    for input in inputs {
        if input.previous_output.is_null() {
            return Err(FactsError::CoinbaseInput);
        }
        if previous_output == Some(input.previous_output) {
            return Err(FactsError::DuplicateInput {
                previous_output: input.previous_output,
            });
        }
        previous_output = Some(input.previous_output);
        if let Some(value) = input.amount_sats {
            if value > maximum {
                return Err(FactsError::InputAmountExceedsMaximum {
                    previous_output: input.previous_output,
                    amount_sats: value,
                });
            }
            total = checked_add(total, value, "input total")?;
            if total > maximum {
                return Err(FactsError::TotalExceedsMaximum {
                    calculation: "input total".to_owned(),
                });
            }
        }
    }
    Ok(())
}
