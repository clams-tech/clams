#![doc = "Resolves funding evidence for node-wallet channel openings."]

use crate::projection::process_bitcoin::node_wallet::review_text;
use clams_bitcoin::archive::SupportInput;
use clams_core::node_wallet_funding::NodeReportedConfirmation;
use clams_journal::bitcoin::ResolvedBitcoinTransaction;
use clams_source::transactions::NativeTransactionRecord;

use crate::ProjectionError;

use super::super::super::common::{
    decode_lnd_transaction, has_wallet_transaction_binding, other_wallet_owns,
    resolve_node_reported_group, review_outcome, transaction_support,
};
use super::super::helpers::node_confirmation;
use super::{OpeningRequest, Reviewed};

pub(super) struct OpeningEvidence {
    pub(super) confirmation: NodeReportedConfirmation,
    pub(super) transaction: ResolvedBitcoinTransaction,
}

pub(super) fn resolve_funding_evidence(
    request: &OpeningRequest<'_>,
) -> Result<Reviewed<OpeningEvidence>, ProjectionError> {
    let (native_support, transaction_record) = match load_native_transaction(request)? {
        Ok(value) => value,
        Err(outcome) => return Ok(Err(outcome)),
    };
    if !has_wallet_transaction_binding(
        request.group,
        request.txid,
        &request.lnd.wallet_source,
        &request.lnd.provider_source,
        &native_support.evidence.record,
        request.source.connection_id,
        transaction_record.raw_transaction_bytes(),
    ) {
        return Ok(Err(review_outcome(
            "funding",
            "wallet_binding_missing",
            serde_json::json!({"source": native_support.evidence}),
        )?));
    }
    match other_wallet_owns(
        request.group,
        request.source.connection_id,
        transaction_record.transaction(),
    ) {
        Ok(false) => {}
        Ok(true) => {
            return Ok(Err(review_outcome(
                "funding",
                "other_wallet_evidence",
                serde_json::json!({"reason": "another wallet owns an input or output of the funding transaction"}),
            )?));
        }
        Err(reason) => {
            return Ok(Err(review_outcome(
                "funding",
                "transaction_evidence_review",
                serde_json::json!({"reason": reason, "source": native_support.evidence}),
            )?));
        }
    }
    let Some(confirmation) = node_confirmation(&transaction_record, request.source.connection_id)?
    else {
        return Ok(Err(review_outcome(
            "funding",
            "node_confirmation_missing",
            serde_json::json!({
                "source": native_support.evidence,
                "observed": review_text::observation_text(transaction_record.observed()),
            }),
        )?));
    };
    let transaction =
        match resolve_node_reported_group(request.group, request.txid_text, request.options) {
            Ok(value) => value,
            Err(reason) => {
                return Ok(Err(review_outcome(
                    "funding",
                    "transaction_evidence_review",
                    serde_json::json!({"reason": reason, "source": native_support.evidence}),
                )?));
            }
        };
    Ok(Ok(OpeningEvidence {
        confirmation,
        transaction,
    }))
}

fn load_native_transaction<'a>(
    request: &OpeningRequest<'a>,
) -> Result<Reviewed<(&'a SupportInput, NativeTransactionRecord)>, ProjectionError> {
    let Some(support) = transaction_support(request.group, request.lnd, request.txid_text) else {
        return Ok(Err(review_outcome(
            "funding",
            "missing_node_transaction",
            serde_json::json!({"reason": "local opening has no retained LND transaction row"}),
        )?));
    };
    let record = match decode_lnd_transaction(support) {
        Ok(value) => value,
        Err(reason) => {
            return Ok(Err(review_outcome(
                "funding",
                "invalid_node_transaction",
                serde_json::json!({"source": support.evidence, "reason": reason}),
            )?));
        }
    };
    Ok(Ok((support, record)))
}
