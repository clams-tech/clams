#![doc = "Bitcoin normalization limits and the caller's input and output purpose claims and normalization request."]
use super::{BitcoinNormalization, BitcoinNormalizationError};
use ::bitcoin::{OutPoint, Transaction};
use clams_bitcoin::{ChainConfirmation, EvidenceRef};
use clams_journal::bitcoin::{InputPurpose, OutputPurpose};
use std::num::NonZeroUsize;

#[doc = r" Per-call resource limits for Bitcoin evidence normalization."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitcoinNormalizationLimits {
    pub(super) transaction_bytes: usize,
    pub(super) purpose_claims: usize,
    pub(super) evidence_refs: usize,
}

impl BitcoinNormalizationLimits {
    #[doc = r" Creates nonzero normalization limits."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`BitcoinNormalizationError::ZeroLimit`] when any limit is zero."]
    pub fn try_new(
        max_transaction_bytes: usize,
        max_purpose_claims: usize,
        max_evidence_refs: usize,
    ) -> Result<Self, BitcoinNormalizationError> {
        for (limit, value) in [
            ("max_transaction_bytes", max_transaction_bytes),
            ("max_purpose_claims", max_purpose_claims),
            ("max_evidence_refs", max_evidence_refs),
        ] {
            if value == 0 {
                return Err(BitcoinNormalizationError::ZeroLimit { limit });
            }
        }
        Ok(Self {
            transaction_bytes: max_transaction_bytes,
            purpose_claims: max_purpose_claims,
            evidence_refs: max_evidence_refs,
        })
    }

    #[doc = r" Returns the maximum consensus-encoded transaction size accepted."]
    #[must_use]
    pub const fn max_transaction_bytes(self) -> usize {
        self.transaction_bytes
    }

    #[doc = r" Returns the transaction byte bound channel compositions enforce: the configured"]
    #[doc = r" maximum, never above the protocol maximum."]
    #[must_use]
    pub(crate) const fn max_validated_transaction_bytes(self) -> usize {
        if self.transaction_bytes < clams_bitcoin::MAX_TRANSACTION_BYTES {
            self.transaction_bytes
        } else {
            clams_bitcoin::MAX_TRANSACTION_BYTES
        }
    }

    #[doc = r" Whether retained normalization provenance stays within the evidence-reference bound."]
    #[doc = r""]
    #[doc = r" An absent or unbound normalization retains nothing that could be bounded, so it is"]
    #[doc = r" not admitted."]
    #[must_use]
    pub(crate) fn admits(self, normalization: Option<&BitcoinNormalization>) -> bool {
        let Some(BitcoinNormalization::Bound {
            provenance,
            observation,
            ..
        }) = normalization
        else {
            return false;
        };
        observation.ownership_scope().connections().len() <= self.evidence_refs
            && provenance
                .evidence()
                .iter()
                .try_fold(0usize, |count, item| {
                    count.checked_add(item.evidence().len())
                })
                .is_some_and(|count| count <= self.evidence_refs)
    }

    #[doc = r" Returns the maximum total input and output purpose claim count."]
    #[must_use]
    pub const fn max_purpose_claims(self) -> usize {
        self.purpose_claims
    }

    #[doc = r" Returns the maximum total evidence references retained in provenance."]
    #[must_use]
    pub const fn max_evidence_refs(self) -> usize {
        self.evidence_refs
    }

    pub(super) fn cap_evidence_refs(self, maximum: NonZeroUsize) -> Self {
        Self {
            evidence_refs: self.evidence_refs.min(maximum.get()),
            ..self
        }
    }
}

impl Default for BitcoinNormalizationLimits {
    fn default() -> Self {
        Self {
            transaction_bytes: clams_bitcoin::MAX_TRANSACTION_BYTES,
            purpose_claims: 100_000,
            evidence_refs: 100_000,
        }
    }
}

#[doc = r" An evidenced purpose assertion for one transaction input."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputPurposeClaim {
    pub(super) previous_output: OutPoint,
    pub(super) purpose: InputPurpose,
    pub(super) evidence: EvidenceRef,
}

impl InputPurposeClaim {
    #[doc = r" Creates an input purpose assertion."]
    #[must_use]
    pub const fn new(
        previous_output: OutPoint,
        purpose: InputPurpose,
        evidence: EvidenceRef,
    ) -> Self {
        Self {
            previous_output,
            purpose,
            evidence,
        }
    }

    #[doc = r" Returns the asserted input."]
    #[must_use]
    pub const fn previous_output(&self) -> OutPoint {
        self.previous_output
    }

    #[doc = r" Returns the asserted purpose."]
    #[must_use]
    pub const fn purpose(&self) -> InputPurpose {
        self.purpose
    }

    #[doc = r" Returns the supporting record reference."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
}

#[doc = r" An evidenced purpose assertion for one transaction output."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputPurposeClaim {
    pub(super) vout: u32,
    pub(super) purpose: OutputPurpose,
    pub(super) evidence: EvidenceRef,
}

impl OutputPurposeClaim {
    #[doc = r" Creates an output purpose assertion."]
    #[must_use]
    pub const fn new(vout: u32, purpose: OutputPurpose, evidence: EvidenceRef) -> Self {
        Self {
            vout,
            purpose,
            evidence,
        }
    }

    #[doc = r" Returns the asserted output index."]
    #[must_use]
    pub const fn vout(&self) -> u32 {
        self.vout
    }

    #[doc = r" Returns the asserted purpose."]
    #[must_use]
    pub const fn purpose(&self) -> OutputPurpose {
        self.purpose
    }

    #[doc = r" Returns the supporting record reference."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
}

#[doc = r" Borrowed evidence required to normalize one raw transaction."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitcoinNormalizationRequest<'a> {
    pub(super) allocation: Option<&'a super::AllocationClaim>,
    pub(super) transaction: &'a Transaction,
    pub(super) observed: &'a EvidenceRef,
    pub(super) confirmation: Option<ChainConfirmation>,
    pub(super) input_purposes: &'a [InputPurposeClaim],
    pub(super) output_purposes: &'a [OutputPurposeClaim],
    pub(super) default_input_purpose: InputPurpose,
    pub(super) default_output_purpose: OutputPurpose,
}

impl<'a> BitcoinNormalizationRequest<'a> {
    #[doc = r" Returns the complete observed transaction, including its witness."]
    #[must_use]
    pub const fn transaction(self) -> &'a Transaction {
        self.transaction
    }

    #[doc = r" Returns the immutable native transaction observation reference."]
    #[must_use]
    pub const fn observed(self) -> &'a EvidenceRef {
        self.observed
    }

    #[doc = r" Returns the submitted active-chain inclusion assertion."]
    #[must_use]
    pub const fn confirmation(self) -> Option<ChainConfirmation> {
        self.confirmation
    }

    #[doc = r" Returns all submitted input-purpose assertions, including conflicts."]
    #[must_use]
    pub const fn input_purposes(self) -> &'a [InputPurposeClaim] {
        self.input_purposes
    }

    #[doc = r" Returns all submitted output-purpose assertions, including conflicts."]
    #[must_use]
    pub const fn output_purposes(self) -> &'a [OutputPurposeClaim] {
        self.output_purposes
    }

    #[doc = r" Creates a normalization request without performing work or validation."]
    #[must_use]
    pub const fn new(
        transaction: &'a Transaction,
        observed: &'a EvidenceRef,
        confirmation: Option<ChainConfirmation>,
        input_purposes: &'a [InputPurposeClaim],
        output_purposes: &'a [OutputPurposeClaim],
    ) -> Self {
        Self {
            transaction,
            observed,
            confirmation,
            input_purposes,
            output_purposes,
            default_input_purpose: InputPurpose::Unknown,
            default_output_purpose: OutputPurpose::Unknown,
            allocation: None,
        }
    }

    #[doc = "Applies explicit user allocation claims alongside the observed source facts."]
    #[must_use]
    pub const fn with_allocation(mut self, allocation: Option<&'a super::AllocationClaim>) -> Self {
        self.allocation = allocation;
        self
    }

    #[doc = r" Missing purpose claims resolve as ordinary instead of unknown."]
    #[must_use]
    pub const fn with_ordinary_purpose_defaults(mut self) -> Self {
        self.default_input_purpose = InputPurpose::Ordinary;
        self.default_output_purpose = OutputPurpose::Ordinary;
        self
    }
}
