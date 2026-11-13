#![doc = "Selects the candidate transaction for a node-wallet receipt."]

use clams_bitcoin::archive::SupportInput;

use crate::projection::process_bitcoin::EvidenceGroup;

use super::super::super::super::{LndSource, Source};
use super::super::super::common::transaction_support;

pub(in crate::projection::process_bitcoin::node_wallet::receipt) struct Candidate<'a> {
    pub source: &'a Source,
    pub lnd: &'a LndSource,
    pub support: &'a SupportInput,
}

pub(in crate::projection::process_bitcoin::node_wallet::receipt) fn select_candidate<'a>(
    group: &'a EvidenceGroup,
    txid: &str,
    source: &'a Source,
    lnd: &'a LndSource,
) -> Result<Option<Candidate<'a>>, (&'static str, String)> {
    let Ok(parsed_txid) = txid.parse::<bitcoin::Txid>() else {
        return Err((
            "invalid_transaction_id",
            "requested txid is invalid".to_owned(),
        ));
    };
    if parsed_txid.to_string() != txid {
        return Err((
            "noncanonical_transaction_id",
            "requested txid is not canonical".to_owned(),
        ));
    }
    Ok(
        transaction_support(group, lnd, txid).map(|support| Candidate {
            source,
            lnd,
            support,
        }),
    )
}
