#![doc = "Close source trait and header driving channel close preparation."]
use super::{
    CloseAudit, CloseFailure, ClosePreparation, CloseProcessingLimits, CloseReview,
    has_unknown_party, plan_close,
};
use crate::bitcoin::{BitcoinNormalization, processing::BitcoinSpendEvidence};
use crate::prepared::{AuditedOutcome, Preparation, PreparedAudit};
use bitcoin::{Network, Transaction};
use clams_bitcoin::{ChainConfirmation, EvidenceRef};
use clams_journal::channel::{ChannelClose, CloseParty};
use clams_ledger::AssetId;

#[doc = r" Facts every funding-spending close shares, whatever its protocol."]
#[derive(Clone, Copy)]
pub(crate) struct CloseHeader<'a> {
    pub network: Network,
    pub archive: &'a EvidenceRef,
    pub snapshot: &'a EvidenceRef,
    pub observed: &'a EvidenceRef,
    pub confirmation: Option<ChainConfirmation>,
    pub transaction: &'a Transaction,
    pub spends: &'a BitcoinSpendEvidence,
    #[doc = r" Networks of the protocol evidence and the ownership scope; both must match."]
    pub evidence_networks: [Network; 2],
}

impl<'a> CloseHeader<'a> {
    #[doc = r" Gathers the shared facts; `evidence_networks` are the protocol and ownership networks."]
    pub(crate) const fn new(
        network: Network,
        references: [&'a EvidenceRef; 3],
        confirmation: Option<ChainConfirmation>,
        transaction: &'a Transaction,
        spends: &'a BitcoinSpendEvidence,
        evidence_networks: [Network; 2],
    ) -> Self {
        let [archive, snapshot, observed] = references;
        Self {
            network,
            archive,
            snapshot,
            observed,
            confirmation,
            transaction,
            spends,
            evidence_networks,
        }
    }
}

#[doc = r" Participants of a close, or the reason they cannot be established yet."]
pub(crate) type CloseParties = Result<Vec<CloseParty>, CloseReview>;

#[doc = r" One close protocol's evidence and rules; the shared driver orders the steps."]
pub(crate) trait CloseSource<'a>: Copy + Into<CloseHeader<'a>> {
    #[doc = r" Owned evidence retained in the audit once the bounds pass."]
    type Evidence: From<Self>;
    #[doc = r" Protocol facts established by interpreting the transaction."]
    type Verified;
    #[doc = r" Why the protocol cannot interpret the transaction."]
    type ProtocolReview;

    fn check_bounds(self, limits: CloseProcessingLimits) -> Result<(), CloseFailure>;
    fn interpret(self) -> Result<Self::Verified, Self::ProtocolReview>;
    fn parties(self, verified: &Self::Verified) -> Result<CloseParties, CloseFailure>;
    fn normalize(
        self,
        verified: &Self::Verified,
        parties: Vec<CloseParty>,
        limits: CloseProcessingLimits,
        normalization: &mut Option<BitcoinNormalization>,
    ) -> Result<Option<ChannelClose>, CloseFailure>;
}

#[doc = r" The audit a close of protocol `S` retains."]
pub(crate) type SourceAudit<'a, S> = CloseAudit<
    <S as CloseSource<'a>>::Evidence,
    Result<<S as CloseSource<'a>>::Verified, <S as CloseSource<'a>>::ProtocolReview>,
>;

#[doc = r" Validates and plans one close independently of account rules."]
pub(crate) fn prepare_close<'a, S>(
    source: S,
    asset: AssetId,
    limits: CloseProcessingLimits,
) -> AuditedOutcome<SourceAudit<'a, S>, ClosePreparation<SourceAudit<'a, S>>>
where
    S: CloseSource<'a>,
    SourceAudit<'a, S>: PreparedAudit<Limits = CloseProcessingLimits> + Clone,
{
    let header = source.into();
    AuditedOutcome::prepare(
        CloseAudit::new(
            header.network,
            [header.archive, header.snapshot, header.observed],
            header.confirmation,
        ),
        |audit| run(source, asset, limits, audit),
    )
}

fn run<'a, S>(
    source: S,
    asset: AssetId,
    limits: CloseProcessingLimits,
    audit: &mut SourceAudit<'a, S>,
) -> Result<ClosePreparation<SourceAudit<'a, S>>, CloseFailure>
where
    S: CloseSource<'a>,
    SourceAudit<'a, S>: PreparedAudit<Limits = CloseProcessingLimits> + Clone,
{
    let header = source.into();
    source.check_bounds(limits)?;
    audit.retained = Some(S::Evidence::from(source));
    audit.check_funding_spend(
        header.transaction,
        header.spends,
        header.evidence_networks,
        limits.spends,
    )?;
    audit.interpretation = Some(source.interpret());
    let Some(Ok(verified)) = audit.interpretation.as_ref() else {
        return Ok(Preparation::NeedsReview(CloseReview::Protocol));
    };
    let parties = match source.parties(verified)? {
        Ok(parties) => parties,
        Err(reason) => return Ok(Preparation::NeedsReview(reason)),
    };
    if has_unknown_party(&parties) {
        return Ok(Preparation::NeedsReview(CloseReview::Ownership));
    }
    let Some(close) = source.normalize(verified, parties, limits, &mut audit.normalization)? else {
        return Ok(Preparation::NeedsReview(CloseReview::IncompleteBitcoin));
    };
    plan_close(
        audit,
        close,
        asset,
        limits,
        header.transaction.compute_txid(),
    )
}
