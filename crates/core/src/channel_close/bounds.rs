#![doc = "Bound checks for channel close processing."]
use super::CloseProcessingLimits;
use crate::bitcoin::processing::BitcoinSpendEvidence;
use bitcoin::Transaction;

#[doc = r" Sizes of one close's evidence that the shared processing bounds constrain."]
#[derive(Clone, Copy)]
pub(crate) struct CloseBounds<'a> {
    pub transaction: &'a Transaction,
    pub spends: &'a BitcoinSpendEvidence,
    #[doc = r" Input purposes, output purposes and any further per-output claims."]
    pub purpose_claims: [usize; 3],
}

impl CloseBounds<'_> {
    #[doc = r" Whether the evidence stays within every shared byte, count and reference bound."]
    pub(crate) fn within(self, limits: CloseProcessingLimits) -> bool {
        let max_bytes = limits.normalization.max_validated_transaction_bytes();
        let claims = self
            .purpose_claims
            .iter()
            .try_fold(1usize, |sum, count| sum.checked_add(*count));
        let refs = claims.and_then(|count| count.checked_add(8));
        self.transaction.total_size() <= max_bytes
            && self.transaction.input.len() <= limits.spends.max_input_sets()
            && limits.spends.admits(self.spends)
            && claims.is_some_and(|count| count <= limits.normalization.max_purpose_claims())
            && refs.is_some_and(|count| count <= limits.normalization.max_evidence_refs())
    }
}
