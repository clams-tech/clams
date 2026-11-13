#![doc = "Channel close processing limits and audit record."]
use super::CloseFailure;
use crate::bitcoin::{
    BitcoinNormalization, BitcoinNormalizationLimits,
    processing::{
        BitcoinSpendCheck, BitcoinSpendError, BitcoinSpendEvidence, BitcoinSpendLimits,
        check_transaction_spends,
    },
};
use crate::prepared::PreparedSource;
use bitcoin::{Network, Transaction};
use clams_bitcoin::{ChainConfirmation, EvidenceRef};
use clams_journal::channel::ChannelClose;

#[doc = r" Per-transaction bounds applied before copying evidence."]
#[derive(Debug, Clone, Copy, Default)]
pub struct CloseProcessingLimits {
    #[doc = r" Raw transaction, purpose and provenance bounds. The evidence-reference"]
    #[doc = r" limit also bounds the complete ownership scope wallet count."]
    pub normalization: BitcoinNormalizationLimits,
    #[doc = r" Complete spend-set bounds."]
    pub spends: BitcoinSpendLimits,
}

#[doc = r" Reproducible transaction-local audit, including unsuccessful outcomes."]
#[doc = r""]
#[doc = r" `E` is the retained evidence and `I` the protocol interpretation result."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseAudit<E, I> {
    #[doc = r" Explicit requested network."]
    pub network: Network,
    #[doc = r" Durable complete submitted artifact; retained even when bounds reject copying."]
    pub archive: EvidenceRef,
    #[doc = r" Spend snapshot assertion."]
    pub snapshot: EvidenceRef,
    #[doc = r" Original transaction reference."]
    pub observed: EvidenceRef,
    #[doc = r" Submitted active-chain assertion."]
    pub confirmation: Option<ChainConfirmation>,
    #[doc = r" Full transaction and final-state evidence when within bounds."]
    pub retained: Option<E>,
    #[doc = r" Protocol validation result, including review reason."]
    pub interpretation: Option<I>,
    #[doc = r" Transaction normalization and ownership provenance."]
    pub normalization: Option<BitcoinNormalization>,
    #[doc = r" Bounded complete submitted spend sets after validation."]
    pub spends: Option<BitcoinSpendEvidence>,
    #[doc = r" Independent spend validation result."]
    pub spend_check: Option<Result<BitcoinSpendCheck, BitcoinSpendError>>,
}

impl<E, I> CloseAudit<E, I> {
    #[doc = r" Starts an audit that has retained and checked nothing yet."]
    pub(crate) fn new(
        network: Network,
        references: [&EvidenceRef; 3],
        confirmation: Option<ChainConfirmation>,
    ) -> Self {
        let [archive, snapshot, observed] = references;
        Self {
            network,
            archive: archive.clone(),
            snapshot: snapshot.clone(),
            observed: observed.clone(),
            confirmation,
            retained: None,
            interpretation: None,
            normalization: None,
            spends: None,
            spend_check: None,
        }
    }

    #[doc = r" Records the spend sets, requires every supplied network to match the audit's, then"]
    #[doc = r" checks the funding-input spends and records the result, even when malformed."]
    pub(crate) fn check_funding_spend(
        &mut self,
        transaction: &Transaction,
        spends: &BitcoinSpendEvidence,
        evidence_networks: [Network; 2],
        limits: BitcoinSpendLimits,
    ) -> Result<(), CloseFailure> {
        self.spends = Some(spends.clone());
        if evidence_networks
            .iter()
            .any(|network| *network != self.network)
        {
            return Err(CloseFailure::Network);
        }
        let check =
            check_transaction_spends(transaction, &self.snapshot, self.network, spends, limits);
        self.spend_check = Some(check.clone());
        check?;
        Ok(())
    }

    #[doc = r" Whether the funding spend was established unique by the recorded check."]
    pub(crate) fn spend_is_clear(&self) -> bool {
        matches!(self.spend_check, Some(Ok(BitcoinSpendCheck::Clear)))
    }
}

impl<E, V, R> PreparedSource<ChannelClose, CloseAudit<E, Result<V, R>>> {
    #[doc = r" The verified protocol facts of the close."]
    #[doc = r""]
    #[doc = r" A prepared source exists only when the protocol interpreted the transaction."]
    #[must_use]
    pub fn verified(&self) -> Option<&V> {
        self.audit()
            .interpretation
            .iter()
            .flat_map(Result::iter)
            .next()
    }
}
