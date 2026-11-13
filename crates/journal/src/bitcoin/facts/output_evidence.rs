#![doc = "Previous-output value evidence for Bitcoin inputs."]
use crate::slice_position;

use super::{
    ConnectionId, FactsError, InputFact, InputPurpose, OutPoint, OutputPurpose, Ownership,
    Transaction,
};

#[doc = r" A previous transaction bound to the exact output consumed by a new input."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrevoutEvidence {
    pub(super) fact: InputFact,
}
impl PrevoutEvidence {
    #[doc = r" Validates a previous transaction and derives the referenced output value."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`FactsError`] if the transaction ID or output index does not"]
    #[doc = r" match `previous_output`."]
    pub fn try_new(
        previous_output: OutPoint,
        previous_transaction: &Transaction,
        ownership: Ownership,
        purpose: InputPurpose,
    ) -> Result<Self, FactsError> {
        let actual_txid = previous_transaction.compute_txid();
        if actual_txid != previous_output.txid {
            return Err(FactsError::PrevoutTransactionIdMismatch {
                expected: previous_output.txid,
                actual: actual_txid,
            });
        }
        let output_index = slice_position(previous_output.vout, "previous output index")?;
        let output = previous_transaction.output.get(output_index).ok_or(
            FactsError::PrevoutIndexOutOfBounds {
                previous_output,
                output_count: previous_transaction.output.len(),
            },
        )?;
        Ok(Self {
            fact: InputFact::bound(previous_output, output.value.to_sat(), ownership, purpose),
        })
    }

    #[doc = r" Binds the spent-output value a trusted chain source reported for this input."]
    #[doc = r""]
    #[doc = r" The source reports the spent output with the spending transaction, so no"]
    #[doc = r" creating transaction is needed to derive the amount."]
    #[must_use]
    pub fn from_value(
        previous_output: OutPoint,
        value_sats: u64,
        ownership: Ownership,
        purpose: InputPurpose,
    ) -> Self {
        Self {
            fact: InputFact::bound(previous_output, value_sats, ownership, purpose),
        }
    }

    #[doc = r" Binds an input whose previous transaction is not in evidence."]
    #[doc = r""]
    #[doc = r" The amount stays unknown. Whole-transaction conservation is not proven"]
    #[doc = r" from this binding."]
    #[must_use]
    pub const fn unproven(
        previous_output: OutPoint,
        ownership: Ownership,
        purpose: InputPurpose,
    ) -> Self {
        Self {
            fact: InputFact::with_purpose(previous_output, None, ownership, purpose),
        }
    }

    #[doc = r" Returns the validated, derived input fact."]
    #[must_use]
    pub const fn fact(&self) -> InputFact {
        self.fact
    }
}
#[doc = r" Caller evidence for one output; value and script are derived from the transaction."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OutputEvidence {
    pub(super) vout: u32,
    pub(super) ownership: Ownership,
    pub(super) purpose: OutputPurpose,
}
impl OutputEvidence {
    #[doc = r" Creates output ownership and purpose evidence for `vout`."]
    #[must_use]
    pub const fn new(vout: u32, ownership: Ownership, purpose: OutputPurpose) -> Self {
        Self {
            vout,
            ownership,
            purpose,
        }
    }

    #[doc = r" Returns the referenced output index."]
    #[must_use]
    pub const fn vout(&self) -> u32 {
        self.vout
    }
}
#[doc = r" Validated evidence about one transaction output."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OutputFact {
    pub(super) vout: u32,
    pub(super) amount_sats: u64,
    pub(super) ownership: Ownership,
    pub(super) purpose: OutputPurpose,
}
impl OutputFact {
    #[doc = r" Creates low-level caller-asserted ordinary output evidence."]
    #[doc = r""]
    #[doc = r" Prefer [`OutputEvidence::new`] with"]
    #[doc = r" [`crate::bitcoin::TransactionObservation::from_transaction`]."]
    #[must_use]
    pub const fn new(vout: u32, amount_sats: u64, ownership: Ownership) -> Self {
        Self {
            vout,
            amount_sats,
            ownership,
            purpose: OutputPurpose::Ordinary,
        }
    }

    #[doc = r" Creates low-level caller-asserted output evidence with an explicit purpose."]
    #[must_use]
    pub const fn with_purpose(
        vout: u32,
        amount_sats: u64,
        ownership: Ownership,
        purpose: OutputPurpose,
    ) -> Self {
        Self {
            vout,
            amount_sats,
            ownership,
            purpose,
        }
    }

    #[doc = r" Returns the transaction output index."]
    #[must_use]
    pub const fn vout(&self) -> u32 {
        self.vout
    }

    #[doc = r" Returns the output value in satoshis."]
    #[must_use]
    pub const fn amount_sats(&self) -> u64 {
        self.amount_sats
    }

    #[doc = r" Returns the ownership evidence."]
    #[must_use]
    pub const fn ownership(&self) -> Ownership {
        self.ownership
    }

    #[doc = r" Returns the output's economic purpose."]
    #[must_use]
    pub const fn purpose(&self) -> OutputPurpose {
        self.purpose
    }
}
#[doc = r" One in-scope owner's explicit share of a collaborative transaction."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalValueAllocation {
    pub(super) owner: ConnectionId,
    pub(super) received_sats: u64,
    pub(super) paid_sats: u64,
    pub(super) fee_sats: u64,
    pub(super) burn_sats: u64,
}
impl LocalValueAllocation {
    #[doc = r" Creates an explicit allocation for one wallet owner."]
    #[must_use]
    pub const fn new(
        owner: ConnectionId,
        received_sats: u64,
        paid_sats: u64,
        fee_sats: u64,
        burn_sats: u64,
    ) -> Self {
        Self {
            owner,
            received_sats,
            paid_sats,
            fee_sats,
            burn_sats,
        }
    }

    #[doc = r" Returns the allocated wallet owner."]
    #[must_use]
    pub const fn owner(&self) -> ConnectionId {
        self.owner
    }

    #[doc = r" Returns principal received from outside the ownership scope."]
    #[must_use]
    pub const fn received_sats(&self) -> u64 {
        self.received_sats
    }

    #[doc = r" Returns principal paid outside the ownership scope."]
    #[must_use]
    pub const fn paid_sats(&self) -> u64 {
        self.paid_sats
    }

    #[doc = r" Returns this owner's allocated miner fee."]
    #[must_use]
    pub const fn fee_sats(&self) -> u64 {
        self.fee_sats
    }
}
