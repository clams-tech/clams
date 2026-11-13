#![doc = r" LND closes, sweeps and anchor spends from the node's closed-channel rows."]

mod channels;
mod close;
mod histories;
mod spend;
mod spenders;

use histories::Histories;
use spenders::Spenders;

use bitcoin::Txid;
use clams_bitcoin::archive::ArchiveEvidence;
use clams_core::node_wallet_lnd::{LndLifecycle, LndNode};
use clams_ledger::AssetId;

use crate::projection::{bitcoin::BitcoinArchiveOptions, process_bitcoin::Source};
use crate::{ProjectionError, projection::process_bitcoin::EvidenceGroup};

use super::super::LndSource;
use super::NodeWalletOutcome;
use super::claims::Claims;
use super::common::{configured_lnd, network, review_outcome};

fn reviewed(
    kind: &'static str,
    code: &'static str,
    detail: serde_json::Value,
) -> Result<Option<NodeWalletOutcome>, ProjectionError> {
    review_outcome(kind, code, detail).map(Some)
}

use super::posting::{Planned, Poster, outcome_kind, post};

#[doc = r" The archive facts LND closes read before processing: the wallet transactions that spend"]
#[doc = r" each closing transaction and each closed channel's history."]
pub(in crate::projection::process_bitcoin) struct ArchivedCloses {
    spenders: Spenders,
    histories: Histories,
}

impl ArchivedCloses {
    #[doc = r" Reads both for the LND sources of one network."]
    pub(in crate::projection::process_bitcoin) fn load(
        engine: &crate::Engine,
        sources: &[Source],
    ) -> Result<Self, ProjectionError> {
        Ok(Self {
            spenders: Spenders::load(engine, sources)?,
            histories: Histories::load(engine, sources)?,
        })
    }
}

#[doc = r" The archive state and node one LND decision reads."]
pub(super) struct Request<'a> {
    pub group: &'a EvidenceGroup,
    pub spenders: &'a Spenders,
    pub histories: &'a Histories,
    pub source: &'a Source,
    pub lnd: &'a LndSource,
    pub txid: Txid,
    pub txid_text: &'a str,
    pub options: &'a BitcoinArchiveOptions,
    pub asset: AssetId,
}

impl Request<'_> {
    fn node(&self) -> Result<LndNode, ProjectionError> {
        Ok(LndNode {
            network: network(self.source).map_err(ProjectionError::invalid_because(
                "LND archive network is invalid",
            ))?,
            node: self.source.connection_id,
            asset: self.asset,
        })
    }

    #[doc = r" Review code for a closing transaction the user's on-chain source did not"]
    #[doc = r" hydrate: no source is attached to the connection, or it is attached but"]
    #[doc = r" has not fetched the transaction."]
    const fn closing_transaction_missing(&self) -> &'static str {
        if self.lnd.onchain_source_attached {
            "closing_transaction_unavailable"
        } else {
            "closing_transaction_source_missing"
        }
    }
}

#[doc = r" Prepares the closing transaction one of the LND node `source`'s closed-channel"]
#[doc = r" rows names, or a wallet transaction spending its resolutions. Anything else"]
#[doc = r" returns `None`."]
pub(super) fn prepare(
    group: &EvidenceGroup,
    (archived, claims): (&ArchivedCloses, &mut Claims),
    txid_text: &str,
    source: &Source,
    (options, asset): (&BitcoinArchiveOptions, AssetId),
) -> Result<Option<NodeWalletOutcome>, ProjectionError> {
    let Some(lnd) = configured_lnd(source) else {
        return Ok(None);
    };
    let Ok(txid) = txid_text.parse::<Txid>() else {
        return Ok(None);
    };
    let request = Request {
        group,
        spenders: &archived.spenders,
        histories: &archived.histories,
        source,
        lnd,
        txid,
        txid_text,
        options,
        asset,
    };
    let closed = match channels::closed_channels(group, lnd) {
        Ok(closed) => closed,
        Err(reason) => {
            return reviewed(
                "closing",
                "invalid_channel_record",
                serde_json::json!({"reason": reason}),
            );
        }
    };
    let decided = match closed
        .iter()
        .find(|known| known.channel.closing_txid == txid)
    {
        Some(known) => Some(close::prepare(&request, known)?),
        None => spend::prepare(&request, &closed)?,
    };
    match decided {
        Some(decided) => finish(&request, claims, decided),
        None => Ok(None),
    }
}

#[doc = r" A decided LND transaction: its journal, review, or nothing owned."]
pub(super) enum Decided {
    Lifecycle(Box<LndLifecycle>, Bound),
    Review(&'static str, serde_json::Value),
}

#[doc = r" Every retained row one decision relied on. The primary row is the one its"]
#[doc = r" recognized claims descend from; the journal and its review name all of"]
#[doc = r" them."]
pub(super) struct Bound {
    primary: ArchiveEvidence,
    sources: Vec<ArchiveEvidence>,
}

impl Bound {
    pub(super) fn new(primary: &ArchiveEvidence) -> Self {
        Self {
            primary: primary.clone(),
            sources: vec![primary.clone()],
        }
    }

    pub(super) fn bind(&mut self, evidence: &ArchiveEvidence) {
        if !self.sources.contains(evidence) {
            self.sources.push(evidence.clone());
        }
    }
}

fn finish(
    request: &Request<'_>,
    state: &mut Claims,
    decided: Decided,
) -> Result<Option<NodeWalletOutcome>, ProjectionError> {
    let (lifecycle, evidence) = match decided {
        Decided::Review(code, detail) => return reviewed("closing", code, detail),
        Decided::Lifecycle(lifecycle, evidence) => (lifecycle, evidence),
    };
    let (plan, claims) = match *lifecycle {
        LndLifecycle::NotNodeActivity => return Ok(None),
        LndLifecycle::NeedsReview(review) => {
            return reviewed(
                "closing",
                review.code(),
                serde_json::json!({
                    "source": evidence.primary,
                    "sources": evidence.sources,
                    "reason": review.code(),
                }),
            );
        }
        LndLifecycle::Planned { plan, claims, .. } => (plan, claims),
    };
    let poster = Poster {
        source: request.source,
        options: request.options,
        txid_text: request.txid_text,
        evidence: &evidence.primary,
        sources: &evidence.sources,
    };
    let planned = Planned {
        kind: outcome_kind(plan.activity()),
        plans: vec![plan],
        claims,
    };
    post(&poster, state, planned).map(Some)
}
