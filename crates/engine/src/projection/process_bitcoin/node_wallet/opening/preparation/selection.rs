#![doc = "Sorts reported channels into those the node opened and pushes it received."]

use std::collections::BTreeMap;

use bitcoin::OutPoint;
use clams_source::funding::FundingOpener;

use crate::ProjectionError;

use super::super::super::common::review_outcome;
use super::super::helpers::{ChannelCandidate, remote_zero_push};
use super::Reviewed;

pub(super) struct CandidateAssessment {
    pub(super) local_outpoints: Vec<OutPoint>,
    pub(super) received_pushes: Vec<OutPoint>,
}

#[doc = r" Sorts the channels the node reports in this transaction into the ones it opened"]
#[doc = r" and the pushes it received. A channel an owned peer opened is that funder's to book,"]
#[doc = r" push included, so it adds nothing here."]
pub(super) fn assess_candidates(
    candidates: &BTreeMap<OutPoint, ChannelCandidate<'_>>,
    owned_peer: impl Fn(OutPoint) -> Option<clams_ledger::ConnectionId>,
) -> Result<Reviewed<CandidateAssessment>, ProjectionError> {
    let local_outpoints = candidates
        .iter()
        .filter_map(|(outpoint, candidate)| {
            (candidate.record.opener() == Some(FundingOpener::Local)).then_some(*outpoint)
        })
        .collect::<Vec<_>>();
    if !local_outpoints.is_empty() && candidates.len() > 1 {
        return Ok(Err(review_outcome(
            "funding",
            "multiple_channel_outputs",
            serde_json::json!({
                "outpoints": candidates.keys().collect::<Vec<_>>(),
                "reason": "one transaction contains multiple retained LND funding outputs; this path does not allocate its fee across openings",
            }),
        )?));
    }
    let mut assessment = CandidateAssessment {
        local_outpoints,
        received_pushes: Vec::new(),
    };
    for (outpoint, candidate) in candidates {
        match candidate.record.opener() {
            Some(FundingOpener::Local) => {}
            Some(FundingOpener::Remote)
                if owned_peer(*outpoint).is_some()
                    || candidate.record.push().is_none()
                    || remote_zero_push(&candidate.record) => {}
            Some(FundingOpener::Remote) => assessment.received_pushes.push(*outpoint),
            None => {
                return Ok(Err(review_outcome(
                    "funding",
                    "initiator_unavailable",
                    serde_json::json!({
                        "source": candidate.support.evidence,
                        "outpoints": candidates.keys().collect::<Vec<_>>(),
                    }),
                )?));
            }
        }
    }
    Ok(Ok(assessment))
}
