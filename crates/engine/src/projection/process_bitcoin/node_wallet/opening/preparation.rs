#![doc = "Prepares node-wallet channel openings: evidence, planning and posting."]

mod evidence;
mod planning;
mod posting;
mod received;
mod selection;

use std::collections::BTreeMap;

use bitcoin::{OutPoint, Txid};
use clams_ledger::AssetId;

use crate::projection::{
    bitcoin::BitcoinArchiveOptions,
    process_bitcoin::{LndSource, Source},
};
use crate::{ProjectionError, projection::process_bitcoin::EvidenceGroup};

use super::super::{ChannelNodes, NodeWalletOutcome};
use super::helpers::ChannelCandidate;
use evidence::{OpeningEvidence, resolve_funding_evidence};
use planning::{PreparedChannels, prepare_channels};
use posting::{post_channels, skipped_outcome};
use selection::{CandidateAssessment, assess_candidates};

pub(super) type Reviewed<T> = Result<T, NodeWalletOutcome>;

pub(super) struct OpeningRequest<'a> {
    pub(super) group: &'a EvidenceGroup,
    pub(super) source: &'a Source,
    #[doc = r" The owned nodes reporting each channel the transaction funds."]
    pub(super) nodes: &'a ChannelNodes,
    pub(super) lnd: &'a LndSource,
    pub(super) txid: Txid,
    pub(super) txid_text: &'a str,
    pub(super) options: &'a BitcoinArchiveOptions,
    pub(super) asset: AssetId,
}

pub(super) fn prepare_selected<'a>(
    request: &OpeningRequest<'a>,
    candidates: &BTreeMap<OutPoint, ChannelCandidate<'a>>,
) -> Result<NodeWalletOutcome, ProjectionError> {
    let assessment = match assess_candidates(candidates, |outpoint| {
        request.nodes.peer(outpoint, request.source.connection_id)
    })? {
        Ok(assessment) => assessment,
        Err(outcome) => return Ok(outcome),
    };
    if assessment.local_outpoints.is_empty() {
        if assessment.received_pushes.is_empty() {
            return Ok(skipped_outcome());
        }
        return received::prepare_received(request, candidates, &assessment);
    }
    let evidence = match resolve_funding_evidence(request)? {
        Ok(evidence) => evidence,
        Err(outcome) => return Ok(outcome),
    };
    prepare_with_evidence(request, candidates, assessment, &evidence)
}

fn prepare_with_evidence<'a>(
    request: &OpeningRequest<'a>,
    candidates: &BTreeMap<OutPoint, ChannelCandidate<'a>>,
    assessment: CandidateAssessment,
    evidence: &OpeningEvidence,
) -> Result<NodeWalletOutcome, ProjectionError> {
    let prepared = match prepare_channels(request, candidates, assessment, evidence)? {
        Ok(prepared) => prepared,
        Err(outcome) => return Ok(outcome),
    };
    finish_channels(request, &prepared)
}

fn finish_channels(
    request: &OpeningRequest<'_>,
    prepared: &PreparedChannels,
) -> Result<NodeWalletOutcome, ProjectionError> {
    if prepared.plans.is_empty() {
        Ok(skipped_outcome())
    } else {
        post_channels(request, prepared)
    }
}
