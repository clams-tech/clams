#![doc = "Fills typed archive columns from the decoded fact of each LND provider record."]

use super::decode::{ChannelRow, Row};
use crate::connections::lightning_records::{
    invoice, msat, payment_state, seconds, succeeded_htlcs,
};
use clams_source::closing::{decode_lnd_closing_record, decode_lnd_grpc_closing_record};
use clams_source::{
    DatasetKind, DecodedFact, DecodedRecord, NormalizeError, OriginalPayload, RecordEncoding,
    SourceLimits, SourceProtocol,
};
use clams_storage_sqlite::api::catalogue::LndTransport;
use clams_storage_sqlite::{
    LndChannel, LndChannelState, LndForward, LndInvoice, LndPayment, LndPaymentState,
    LndRecordBytes, LndRecordEncoding,
};

#[doc = r" Fills the typed archive columns from the decoded fact of each provider record."]
#[doc = r""]
#[doc = r" A record the decoder rejects is still stored under its native identity so the"]
#[doc = r" journal pass reports it for review exactly as before."]
#[derive(Clone, Copy)]
pub(in crate::connections::lnd) struct Converter {
    pub(in crate::connections::lnd) transport: LndTransport,
    pub(in crate::connections::lnd) limits: SourceLimits,
}

impl Converter {
    fn encoding(self) -> LndRecordEncoding {
        match self.transport {
            LndTransport::Rest => LndRecordEncoding::Json,
            LndTransport::Grpc | LndTransport::Lnc | _ => LndRecordEncoding::Protobuf,
        }
    }

    fn record(self, original: &[u8]) -> LndRecordBytes {
        LndRecordBytes {
            encoding: self.encoding(),
            bytes: original.to_vec(),
        }
    }

    fn decode(
        self,
        dataset: DatasetKind,
        original: &[u8],
    ) -> Result<DecodedRecord, NormalizeError> {
        let version = clams_source::CURRENT_DECODER_VERSION;
        match (self.transport, dataset) {
            (LndTransport::Rest, _) => clams_source::decode_record_versioned(
                SourceProtocol::Lnd,
                dataset,
                original,
                version,
                self.limits,
            ),
            (_, DatasetKind::Invoices) => clams_source::lnd_grpc::decode_lnd_grpc_invoice_record(
                original,
                version,
                self.limits,
            ),
            (_, DatasetKind::Payments) => clams_source::lnd_grpc::decode_lnd_grpc_payment_record(
                original,
                version,
                self.limits,
            ),
            (_, DatasetKind::Forwards) => clams_source::lnd_grpc::decode_lnd_grpc_forward_record(
                original,
                version,
                self.limits,
            ),
            (
                _,
                DatasetKind::Channels
                | DatasetKind::Transactions
                | DatasetKind::ChannelMovements
                | DatasetKind::ChainMovements
                | DatasetKind::OpenChannels
                | DatasetKind::ClosedChannels,
            ) => Err(NormalizeError::UnsupportedRecord {
                protocol: SourceProtocol::Lnd,
                dataset,
                detail: "dataset has no typed archive columns",
            }),
        }
    }

    fn fact(self, dataset: DatasetKind, original: &[u8]) -> Option<DecodedFact> {
        self.decode(dataset, original)
            .into_iter()
            .next()
            .map(|record| record.fact)
    }

    pub(in crate::connections::lnd) fn invoice(self, row: &Row) -> LndInvoice {
        let fact = if let Some(DecodedFact::Invoice(fact)) =
            self.fact(DatasetKind::Invoices, &row.original)
        {
            Some(fact)
        } else {
            None
        };
        invoice(
            format!("lnd-invoice-index:{}", row.key),
            fact.as_ref(),
            row.key,
            self.record(&row.original),
        )
    }

    pub(in crate::connections::lnd) fn payment(self, row: &Row) -> LndPayment {
        let (state, amounts, times, htlcs) = match self.fact(DatasetKind::Payments, &row.original) {
            Some(DecodedFact::Payment(fact)) => (
                payment_state(fact.status),
                Some((
                    fact.payment_hash,
                    msat(fact.principal),
                    msat(fact.gross),
                    msat(fact.fee),
                )),
                (seconds(Some(fact.created_at)), seconds(fact.completed_at)),
                succeeded_htlcs(&fact),
            ),
            _ => (LndPaymentState::InFlight, None, (None, None), Vec::new()),
        };
        LndPayment {
            group_id: None,
            part_id: None,
            provider_id: format!("lnd-payment-index:{}", row.key).into_bytes(),
            payment_hash: amounts.map(|(hash, ..)| hash),
            state,
            amount_msat: amounts.and_then(|(_, amount, ..)| amount),
            sent_msat: amounts.and_then(|(_, _, sent, _)| sent),
            fee_msat: amounts.and_then(|(.., fee)| fee),
            created_at: times.0.unwrap_or_default(),
            completed_at: times.1,
            payment_index: row.key,
            htlcs,
            record: self.record(&row.original),
        }
    }

    pub(in crate::connections::lnd) fn forward(self, row: &Row) -> LndForward {
        let fact = if let Some(DecodedFact::Forward(fact)) =
            self.fact(DatasetKind::Forwards, &row.original)
        {
            Some(fact)
        } else {
            None
        };
        LndForward {
            state: clams_storage_sqlite::LndForwardState::Settled,
            provider_id: format!("lnd-forward-timestamp-ns:{}", row.key).into_bytes(),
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
            received_at: row.key / 1_000_000_000,
            resolved_at: fact.as_ref().and_then(|fact| seconds(fact.resolved_at)),
            timestamp_ns: row.key,
            record: self.record(&row.original),
        }
    }

    #[doc = r" The short channel id a closed-channel row reports, as HTLC and forward records write it."]
    #[doc = r" A row the closing decoder rejects names none; its close stays in review."]
    fn closed_channel_facts(self, original: &[u8]) -> (Option<Vec<u8>>, Option<bitcoin::Txid>) {
        let max_bytes = usize::try_from(self.limits.max_payload_bytes).unwrap_or(usize::MAX);
        let decoded = match self.transport {
            LndTransport::Rest => decode_lnd_closing_record(
                &OriginalPayload::new(original.to_vec(), RecordEncoding::Json),
                max_bytes,
            ),
            LndTransport::Grpc | LndTransport::Lnc => decode_lnd_grpc_closing_record(
                &OriginalPayload::new(original.to_vec(), RecordEncoding::Protobuf),
                max_bytes,
            ),
            _ => return (None, None),
        };
        match decoded {
            Ok(record) => (
                record
                    .short_channel_id()
                    .map(|scid| scid.to_string().into_bytes()),
                record.closing_txid(),
            ),
            Err(error) => {
                tracing::debug!(
                    error = crate::logging::as_error(&error),
                    "skipping LND closed channel facts that could not be decoded"
                );
                (None, None)
            }
        }
    }

    pub(in crate::connections::lnd) fn channel(
        self,
        row: ChannelRow,
        push_sat: Option<u64>,
        state: LndChannelState,
    ) -> LndChannel {
        let (channel_id, closing_txid) = match state {
            LndChannelState::Open => (
                row.short_channel_id
                    .map(|scid| scid.to_string().into_bytes()),
                None,
            ),
            LndChannelState::Closed => self.closed_channel_facts(&row.original),
        };
        LndChannel {
            provider_id: row.source_id.into_bytes(),
            funding_txid: row.outpoint.txid,
            funding_vout: row.outpoint.vout,
            capacity_sat: None,
            opened_height: None,
            closed_height: None,
            closing_txid,
            push_sat,
            channel_id,
            remote_node: None,
            record: self.record(&row.original),
        }
    }
}
