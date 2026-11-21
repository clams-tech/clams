#![doc = "Wallet withdrawals retained by CLN as movements after the raw transaction is absent."]
use super::super::{
    NodeWalletDecision, Owner,
    claims::Claims,
    common::network,
    posting::{Planned, Poster, post},
};
use crate::ProjectionError;
use bitcoin::{OutPoint, Txid};
use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord};
use clams_source::movements::{
    MovementAccount, MovementKind, NativeMovementRecord, decode_cln_movement_record,
};
use std::collections::BTreeSet;

pub(super) fn withdrawal(
    owner: &Owner<'_>,
    txid: Txid,
    claims: &mut Claims,
) -> Result<NodeWalletDecision, ProjectionError> {
    let source = owner.source;
    let Some((moves, sources)) = evidence(owner, txid)? else {
        return Ok(NodeWalletDecision::Nothing);
    };
    let Some(evidence) = sources.first() else {
        return Ok(NodeWalletDecision::Nothing);
    };
    let net = network(source).map_err(ProjectionError::invalid_because("invalid node network"))?;
    let Some(tip) = source.core_ln_tip else {
        return Ok(NodeWalletDecision::Nothing);
    };
    let Some((plan, unallocated)) = clams_core::node_wallet_core_ln::wallet_withdrawal(
        net,
        source.connection_id,
        owner.asset,
        txid,
        None,
        &moves,
        tip,
    )
    .map_err(ProjectionError::invalid_because(
        "invalid detached CLN withdrawal",
    ))?
    else {
        return Ok(NodeWalletDecision::Nothing);
    };
    let mut outcome = post(
        &Poster {
            source,
            options: owner.options,
            txid_text: owner.txid,
            evidence,
            sources: &sources,
        },
        claims,
        Planned {
            kind: "ordinary",
            plans: vec![plan],
            claims: clams_core::node_wallet_claims::NodeWalletClaims::default(),
        },
    )?;
    if unallocated > 0 {
        outcome.related_details.push(crate::projection::issue_detail::NodeReview {
            code: "wallet_withdrawal_allocation_unknown".into(),
            detail: format!("CLN reports the wallet spend and external payment. The remaining {unallocated} sat have no reported destination or fee allocation."),
        });
    }
    Ok(NodeWalletDecision::Outcome(outcome))
}

type WithdrawalEvidence = (Vec<NativeMovementRecord>, Vec<ArchiveEvidence>);

fn evidence(owner: &Owner<'_>, txid: Txid) -> Result<Option<WithdrawalEvidence>, ProjectionError> {
    let source = owner.source;
    let native = crate::connections::core_ln::native_wallet_source(source.connection_id);
    let mut moves = Vec::new();
    let mut spent = BTreeSet::new();
    let mut competing = BTreeSet::new();
    let mut sources = Vec::new();
    for entry in &owner.group.records {
        if matches!(
            entry,
            BitcoinArchiveRecord::Transaction(_) | BitcoinArchiveRecord::NativeTransaction(_)
        ) {
            return Ok(None);
        }
        if let BitcoinArchiveRecord::Ownership(row) = entry
            && row.owned
        {
            if row.evidence.source != native {
                return Ok(None);
            }
            let limit = clams_source::cln_rest::Limits::new(
                owner.options.preparation.processing.max_native_record_bytes,
            )
            .map_err(ProjectionError::invalid_because(
                "invalid CLN wallet output limit",
            ))?;
            let fund = clams_source::cln_rest::decode_fund_output(&row.payload.bytes, limit)
                .map_err(ProjectionError::invalid_because(
                    "invalid CLN wallet output",
                ))?;
            if fund.reported_spent() {
                spent.insert(fund.outpoint());
            }
        }
        let BitcoinArchiveRecord::ChainMovement(row) = entry else {
            continue;
        };
        if row.evidence.source != native {
            continue;
        }
        let record = decode_cln_movement_record(
            &row.payload,
            MovementKind::Chain,
            owner.options.preparation.processing.max_native_record_bytes,
        )
        .map_err(ProjectionError::invalid_because(
            "invalid CLN wallet movement",
        ))?;
        if let Some(chain) = record.chain()
            && chain.spending_txid().is_some_and(|spender| spender != txid)
            && chain.blockheight() > 0
        {
            competing.insert(chain.utxo());
        }
        if record
            .chain()
            .is_some_and(|c| c.spending_txid().unwrap_or(c.utxo().txid) == txid)
        {
            moves.push(record);
            sources.push(row.evidence.clone());
        }
    }
    if moves
        .iter()
        .filter(|m| m.account() == &MovementAccount::Wallet && m.primary_tag() == "withdrawal")
        .filter_map(NativeMovementRecord::chain)
        .map(clams_source::movements::NativeChainMovement::utxo)
        .any(|point: OutPoint| competing.contains(&point) || !spent.contains(&point))
    {
        return Ok(None);
    }
    Ok(Some((moves, sources)))
}
