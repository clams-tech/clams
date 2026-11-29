#![doc = "Fills typed archive columns from the decoded fact of each Core Lightning provider record."]

use super::decode::Row;
use crate::connections::lightning_records::{invoice, msat, payment_state, seconds};
use clams_source::{
    DatasetKind, DecodedFact, EntityStatus, OriginalPayload, RecordEncoding, SourceLimits,
    SourceProtocol,
    movements::{
        MovementKind, NativeChainMovement, NativeMovementRecord, decode_cln_movement_record,
    },
};
use clams_storage_sqlite::{
    ClnMove, LndForward, LndInvoice, LndPayment, LndPaymentState, LndRecordBytes, LndRecordEncoding,
};

#[doc = r" Fills the typed archive columns from the decoded fact of each provider record."]
#[doc = r""]
#[doc = r" A record the decoder rejects is still stored under its native identity so the"]
#[doc = r" journal pass reports it for review. Invoice, payment and forward rows carry the"]
#[doc = r" node's updated index in the index column that resumes pending reads."]
#[doc = r""]
#[doc = r" An unpaid invoice and a pending payment part are not archived: they moved no value, and"]
#[doc = r" any later change of state raises their updated index, so the stream reads them again past"]
#[doc = r" its cursor. Forwards arrive already filtered to settled ones by the request."]
#[derive(Clone, Copy)]
pub(in crate::connections::core_ln) struct Converter {
    pub(in crate::connections::core_ln) limits: SourceLimits,
}

fn record(original: &[u8]) -> LndRecordBytes {
    LndRecordBytes {
        encoding: LndRecordEncoding::Json,
        bytes: original.to_vec(),
    }
}

impl Converter {
    fn fact(self, dataset: DatasetKind, original: &[u8]) -> Option<DecodedFact> {
        clams_source::decode_record_versioned(
            SourceProtocol::Cln,
            dataset,
            original,
            clams_source::CURRENT_DECODER_VERSION,
            self.limits,
        )
        .into_iter()
        .next()
        .map(|decoded| decoded.fact)
    }

    pub(in crate::connections::core_ln) fn invoice(self, row: &Row) -> Option<LndInvoice> {
        let fact = match self.fact(DatasetKind::Invoices, &row.original) {
            Some(DecodedFact::Invoice(fact)) => Some(fact),
            _ => None,
        };
        if fact
            .as_ref()
            .is_some_and(|fact| fact.status == EntityStatus::Pending)
        {
            return None;
        }
        Some(invoice(
            format!("cln-invoice-index:{}", row.created_index),
            fact.as_ref(),
            row.updated_index,
            record(&row.original),
        ))
    }

    pub(in crate::connections::core_ln) fn payment(self, row: &Row) -> Option<LndPayment> {
        let part = match self.fact(DatasetKind::Payments, &row.original) {
            Some(DecodedFact::PaymentPart(part)) => Some(part),
            _ => None,
        };
        if part
            .as_ref()
            .is_some_and(|part| part.status == EntityStatus::Pending)
        {
            return None;
        }
        let principal = part.as_ref().and_then(|part| part.principal.and_then(msat));
        let sent = part.as_ref().and_then(|part| msat(part.amount_sent));
        Some(LndPayment {
            provider_id: format!("cln-payment-index:{}", row.created_index).into_bytes(),
            payment_hash: part.as_ref().map(|part| part.payment_hash),
            group_id: part.as_ref().map(|part| part.group_id),
            part_id: part.as_ref().map(|part| part.part_id),
            state: part
                .as_ref()
                .map_or(LndPaymentState::InFlight, |part| payment_state(part.status)),
            amount_msat: principal,
            sent_msat: sent,
            fee_msat: principal.zip(sent).and_then(|(a, b)| b.checked_sub(a)),
            created_at: part
                .as_ref()
                .and_then(|part| seconds(Some(part.created_at)))
                .unwrap_or_default(),
            completed_at: part.as_ref().and_then(|part| seconds(part.completed_at)),
            payment_index: row.updated_index,
            htlcs: Vec::new(),
            record: record(&row.original),
        })
    }

    pub(in crate::connections::core_ln) fn forward(self, row: &Row) -> LndForward {
        let fact = match self.fact(DatasetKind::Forwards, &row.original) {
            Some(DecodedFact::Forward(fact)) => Some(fact),
            _ => None,
        };
        LndForward {
            state: clams_storage_sqlite::LndForwardState::Settled,
            provider_id: format!("cln-forward-index:{}", row.created_index).into_bytes(),
            in_channel: fact
                .as_ref()
                .map(|fact| fact.incoming_channel.clone().into_bytes()),
            out_channel: fact
                .as_ref()
                .map(|fact| fact.outgoing_channel.clone().into_bytes()),
            in_msat: fact
                .as_ref()
                .and_then(|fact| msat(fact.amount_in))
                .unwrap_or_default(),
            out_msat: fact.as_ref().and_then(|fact| msat(fact.amount_out)),
            fee_msat: fact.as_ref().and_then(|fact| msat(fact.fee)),
            received_at: fact
                .as_ref()
                .and_then(|fact| seconds(fact.received_at))
                .unwrap_or_default(),
            resolved_at: fact.as_ref().and_then(|fact| seconds(fact.resolved_at)),
            timestamp_ns: row.updated_index,
            record: record(&row.original),
        }
    }

    pub(in crate::connections::core_ln) fn movement(
        self,
        kind: MovementKind,
        row: &Row,
    ) -> ClnMove {
        let prefix = match kind {
            MovementKind::Channel => "cln-channel-movement-index",
            MovementKind::Chain => "cln-chain-movement-index",
        };
        let payload = OriginalPayload::new(row.original.clone(), RecordEncoding::Json);
        let max = usize::try_from(self.limits.max_payload_bytes).unwrap_or(usize::MAX);
        let decoded = decode_cln_movement_record(&payload, kind, max)
            .into_iter()
            .next();
        ClnMove {
            provider_id: format!("{prefix}:{}", row.created_index).into_bytes(),
            created_index: row.created_index,
            credit_msat: decoded
                .as_ref()
                .map_or(0, NativeMovementRecord::credit_msat),
            debit_msat: decoded.as_ref().map_or(0, NativeMovementRecord::debit_msat),
            channel_id: decoded.as_ref().and_then(|record| match record.account() {
                clams_source::movements::MovementAccount::Channel(channel) => {
                    Some(channel.to_string().into_bytes())
                }
                clams_source::movements::MovementAccount::Wallet
                | clams_source::movements::MovementAccount::External
                | clams_source::movements::MovementAccount::Unknown(_) => None,
            }),
            payment_hash: decoded
                .as_ref()
                .and_then(NativeMovementRecord::payment_hash)
                .map(bitcoin::hashes::Hash::to_byte_array),
            group_id: decoded.as_ref().and_then(NativeMovementRecord::group_id),
            part_id: decoded.as_ref().and_then(NativeMovementRecord::part_id),
            occurred_at: decoded.as_ref().map_or(0, NativeMovementRecord::timestamp),
            outpoint: decoded
                .as_ref()
                .and_then(NativeMovementRecord::chain)
                .map(|chain| (chain.utxo().txid, chain.utxo().vout)),
            height: decoded
                .as_ref()
                .and_then(NativeMovementRecord::chain)
                .map(NativeChainMovement::blockheight),
            record: record(&row.original),
        }
    }
}
