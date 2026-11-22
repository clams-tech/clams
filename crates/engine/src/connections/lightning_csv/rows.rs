#![doc = "Converts mapped source facts to invoice, payment, forward and channel archive rows."]

use super::{LightningCsvImportError as Error, LightningCsvPreviewRow, LightningCsvReceipt};
use bitcoin::hashes::Hash as _;
use clams_source::csv_mapping::CsvRows;
use clams_source::lightning_csv::{Channel, ChannelState, Record, Settlement, decode_row};
use clams_source::movements::{MovementAccount, MovementKind, NativeMovementRecord};
use clams_source::{
    ChannelFact, DatasetKind, DecodedFact, EntityStatus, ExactAmount, ForwardFact, InvoiceFact,
    ObservedPaymentPartFact, PaymentFact, Timestamp,
};
use clams_storage_sqlite::{
    ClnMove, LightningCsvRecords, LndChannel, LndChannelState, LndForward, LndForwardState,
    LndInvoice, LndInvoiceState, LndPayment, LndPaymentState, LndRecordBytes, LndRecordEncoding,
};
use std::collections::BTreeSet;

pub(super) fn prepare(
    document: &CsvRows<'_>,
    mut preview: Option<&mut Vec<LightningCsvPreviewRow>>,
) -> Result<(LightningCsvReceipt, LightningCsvRecords), Error> {
    let mut records = LightningCsvRecords::default();
    let mut identities = BTreeSet::new();
    let mut reviews = 0_usize;
    for row in document.rows() {
        let row_number = row.row_number;
        let record = decode_row(row)?;
        let (dataset, identity) = match &record {
            Record::Settlement(source) => settlement(&mut records, source)?,
            Record::Channel(source) => channel(&mut records, source)?,
        };
        if !identities.insert((dataset, identity)) {
            return Err(Error::Duplicate(row_number));
        }
        let review = review_of(&record);
        if review.is_some() {
            reviews = reviews.saturating_add(1);
        }
        if let Some(preview) = preview.as_mut() {
            preview.push(LightningCsvPreviewRow {
                row_number,
                record,
                review,
            });
        }
    }
    let receipt = LightningCsvReceipt {
        records: identities.len(),
        changed: false,
        reviews,
    };
    Ok((receipt, records))
}

fn review_of(record: &Record) -> Option<&'static str> {
    match record {
        Record::Channel(_) => Some(super::LIFECYCLE_REVIEW),
        Record::Settlement(source) => match &source.fact {
            DecodedFact::PaymentPart(fact)
                if fact.status == EntityStatus::Complete && fact.principal.is_none() =>
            {
                Some("successful payment part has unknown principal and routing-fee allocation")
            }
            DecodedFact::NativeMovement(_) => Some(
                "movement is evidence for a native accounting event and does not book value by itself",
            ),
            DecodedFact::Payment(_)
            | DecodedFact::PaymentPart(_)
            | DecodedFact::Invoice(_)
            | DecodedFact::Forward(_)
            | DecodedFact::Channel(_)
            | DecodedFact::Transaction(_) => None,
        },
    }
}

fn settlement(
    records: &mut LightningCsvRecords,
    source: &Settlement,
) -> Result<(DatasetKind, Vec<u8>), Error> {
    let id = source.id.as_str().as_bytes();
    let record = LndRecordBytes {
        encoding: LndRecordEncoding::Json,
        bytes: serde_json::to_vec(&source.fact)?,
    };
    let dataset = match &source.fact {
        DecodedFact::Invoice(fact) => {
            records.invoices.push(invoice(id.to_vec(), fact, record)?);
            DatasetKind::Invoices
        }
        DecodedFact::Payment(fact) => {
            records.payments.push(payment(id.to_vec(), fact, record)?);
            DatasetKind::Payments
        }
        DecodedFact::Forward(fact) => {
            records.forwards.push(forward(id.to_vec(), fact, record)?);
            DatasetKind::Forwards
        }
        DecodedFact::PaymentPart(fact) => {
            records
                .payments
                .push(payment_part(id.to_vec(), fact, record)?);
            DatasetKind::Payments
        }
        DecodedFact::NativeMovement(fact) => {
            let movement = movement(id.to_vec(), fact, record);
            match fact.kind() {
                MovementKind::Channel => {
                    records.channel_moves.push(movement);
                    DatasetKind::ChannelMovements
                }
                MovementKind::Chain => {
                    records.chain_moves.push(movement);
                    DatasetKind::ChainMovements
                }
            }
        }
        DecodedFact::Channel(_) | DecodedFact::Transaction(_) => {
            return Err(Error::Invalid(
                "unsupported mapped Lightning settlement record",
            ));
        }
    };
    Ok((dataset, id.to_vec()))
}

fn invoice(id: Vec<u8>, fact: &InvoiceFact, record: LndRecordBytes) -> Result<LndInvoice, Error> {
    let state = match fact.status {
        EntityStatus::Complete => LndInvoiceState::Settled,
        EntityStatus::Pending => LndInvoiceState::Open,
        EntityStatus::Failed => LndInvoiceState::Canceled,
        EntityStatus::Unresolved | EntityStatus::Absent => {
            return Err(Error::Invalid("unsupported CSV invoice state"));
        }
    };
    Ok(LndInvoice {
        provider_id: id,
        payment_hash: Some(fact.payment_hash),
        state,
        amount_msat: fact.amount.map(msats).transpose()?,
        received_msat: Some(msats(fact.amount_received)?),
        created_at: available_time(fact.created_at, fact.settled_at)?,
        settled_at: fact.settled_at.map(seconds).transpose()?,
        add_index: 0,
        amp_set_id: None,
        amp_payment_address: None,
        htlcs: Vec::new(),
        record,
    })
}

fn payment(id: Vec<u8>, fact: &PaymentFact, record: LndRecordBytes) -> Result<LndPayment, Error> {
    Ok(LndPayment {
        provider_id: id,
        payment_hash: Some(fact.payment_hash),
        group_id: None,
        part_id: None,
        state: payment_state(fact.status)?,
        amount_msat: Some(msats(fact.principal)?),
        sent_msat: Some(msats(fact.gross)?),
        fee_msat: Some(msats(fact.fee)?),
        created_at: seconds(fact.created_at)?,
        completed_at: fact.completed_at.map(seconds).transpose()?,
        payment_index: 0,
        htlcs: Vec::new(),
        record,
    })
}

fn payment_part(
    id: Vec<u8>,
    fact: &ObservedPaymentPartFact,
    record: LndRecordBytes,
) -> Result<LndPayment, Error> {
    let principal = fact.principal.map(msats).transpose()?;
    let sent = msats(fact.amount_sent)?;
    Ok(LndPayment {
        provider_id: id,
        payment_hash: Some(fact.payment_hash),
        group_id: Some(fact.group_id),
        part_id: Some(fact.part_id),
        state: payment_state(fact.status)?,
        amount_msat: principal,
        sent_msat: Some(sent),
        fee_msat: principal.and_then(|principal| sent.checked_sub(principal)),
        created_at: seconds(fact.created_at)?,
        completed_at: fact.completed_at.map(seconds).transpose()?,
        payment_index: fact.created_index,
        htlcs: Vec::new(),
        record,
    })
}

fn payment_state(status: EntityStatus) -> Result<LndPaymentState, Error> {
    match status {
        EntityStatus::Complete => Ok(LndPaymentState::Succeeded),
        EntityStatus::Pending => Ok(LndPaymentState::InFlight),
        EntityStatus::Failed => Ok(LndPaymentState::Failed),
        EntityStatus::Unresolved | EntityStatus::Absent => {
            Err(Error::Invalid("unsupported CSV payment state"))
        }
    }
}

fn forward(id: Vec<u8>, fact: &ForwardFact, record: LndRecordBytes) -> Result<LndForward, Error> {
    let state = match fact.status {
        EntityStatus::Complete => LndForwardState::Settled,
        EntityStatus::Pending => LndForwardState::Pending,
        EntityStatus::Failed => LndForwardState::Failed,
        EntityStatus::Unresolved | EntityStatus::Absent => {
            return Err(Error::Invalid("unsupported CSV forward state"));
        }
    };
    Ok(LndForward {
        provider_id: id,
        state,
        in_channel: Some(fact.incoming_channel.as_bytes().to_vec()),
        out_channel: Some(fact.outgoing_channel.as_bytes().to_vec()),
        in_msat: msats(fact.amount_in)?,
        out_msat: Some(msats(fact.amount_out)?),
        fee_msat: Some(msats(fact.fee)?),
        received_at: available_time(fact.received_at, fact.resolved_at)?,
        resolved_at: fact.resolved_at.map(seconds).transpose()?,
        timestamp_ns: 0,
        record,
    })
}

fn movement(id: Vec<u8>, fact: &NativeMovementRecord, record: LndRecordBytes) -> ClnMove {
    let channel_id = match fact.account() {
        MovementAccount::Channel(id) => Some(id.to_string().into_bytes()),
        MovementAccount::Wallet | MovementAccount::External | MovementAccount::Unknown(_) => None,
    };
    let chain = fact.chain();
    ClnMove {
        provider_id: id,
        created_index: fact.created_index(),
        credit_msat: fact.credit_msat(),
        debit_msat: fact.debit_msat(),
        channel_id,
        payment_hash: fact
            .payment_hash()
            .map(bitcoin::hashes::Hash::to_byte_array),
        group_id: fact.group_id(),
        part_id: fact.part_id(),
        occurred_at: fact.timestamp(),
        outpoint: chain.map(|fact| {
            let outpoint = fact.utxo();
            (outpoint.txid, outpoint.vout)
        }),
        height: chain.map(clams_source::movements::NativeChainMovement::blockheight),
        record,
    }
}

fn channel(
    records: &mut LightningCsvRecords,
    source: &Channel,
) -> Result<(DatasetKind, Vec<u8>), Error> {
    let id = source.funding.to_string().into_bytes();
    let (state, closing_txid) = match source.state {
        ChannelState::Open => (LndChannelState::Open, None),
        ChannelState::Closed(closing_txid) => (LndChannelState::Closed, closing_txid),
    };
    records.channels.push((
        state,
        LndChannel {
            provider_id: id.clone(),
            funding_txid: source.funding.txid,
            funding_vout: source.funding.vout,
            capacity_sat: source.capacity_sat,
            opened_height: source.opened_height,
            closed_height: source.closed_height,
            closing_txid,
            push_sat: None,
            channel_id: Some(source.channel_id.as_str().as_bytes().to_vec()),
            record: LndRecordBytes {
                encoding: LndRecordEncoding::Json,
                bytes: serde_json::to_vec(&DecodedFact::Channel(ChannelFact {
                    channel_id: source.channel_id.as_str().to_owned(),
                    funding_txid: Some(source.funding.txid.to_byte_array()),
                    funding_output_index: Some(source.funding.vout),
                    remote_node: None,
                    capacity: None,
                    active: Some(state == LndChannelState::Open),
                }))?,
            },
        },
    ));
    Ok((DatasetKind::Channels, id))
}

fn msats(amount: ExactAmount) -> Result<u64, Error> {
    let mantissa = amount.into_amount().value().mantissa();
    u64::try_from(mantissa).map_err(|error| {
        Error::Storage(clams_storage_sqlite::api::StorageError::invalid_because(
            "invalid Lightning CSV millisatoshi amount",
        )(error))
    })
}

fn available_time(first: Option<Timestamp>, second: Option<Timestamp>) -> Result<u64, Error> {
    seconds(first.or(second).ok_or(Error::Invalid(
        "Lightning CSV records require creation or settlement time",
    ))?)
}

fn seconds(timestamp: Timestamp) -> Result<u64, Error> {
    u64::try_from(timestamp.seconds()).map_err(|error| {
        Error::Storage(clams_storage_sqlite::api::StorageError::invalid_because(
            "Lightning CSV timestamps must be after the Unix epoch",
        )(error))
    })
}
