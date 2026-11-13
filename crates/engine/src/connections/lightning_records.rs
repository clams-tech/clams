#![doc = r" Conversions and the checkpoint commit shared by the LND and Core Lightning archive syncs."]

use clams_source::{EntityStatus, ExactAmount, InvoiceFact, PaymentFact, Timestamp};
use clams_storage_sqlite::{LndHtlc, LndInvoice, LndInvoiceState, LndPaymentState, LndRecordBytes};

#[doc = "A checkpoint closes once it holds at least this many records, or at the end of the history; page size only sets how many requests that takes."]
pub(crate) const RECORDS_PER_CHECKPOINT: usize = 1_000;

pub(crate) fn msat(amount: ExactAmount) -> Option<u64> {
    let amount = amount.into_amount();
    if amount.precision() != 3 {
        return None;
    }
    u64::try_from(amount.value().mantissa()).into_iter().next()
}

pub(crate) fn seconds(timestamp: Option<Timestamp>) -> Option<u64> {
    timestamp.and_then(|value| u64::try_from(value.seconds()).into_iter().next())
}

pub(crate) const fn invoice_state(status: EntityStatus) -> LndInvoiceState {
    match status {
        EntityStatus::Complete => LndInvoiceState::Settled,
        EntityStatus::Failed => LndInvoiceState::Canceled,
        EntityStatus::Pending | EntityStatus::Unresolved | EntityStatus::Absent => {
            LndInvoiceState::Open
        }
    }
}

pub(crate) const fn payment_state(status: EntityStatus) -> LndPaymentState {
    match status {
        EntityStatus::Complete => LndPaymentState::Succeeded,
        EntityStatus::Failed => LndPaymentState::Failed,
        EntityStatus::Pending | EntityStatus::Unresolved | EntityStatus::Absent => {
            LndPaymentState::InFlight
        }
    }
}

#[doc = r" Fills the typed invoice columns from the decoded fact; `resume_index` is the node's own index"]
#[doc = r" for the record. A record the decoder rejected stays open under its native identity."]
pub(crate) fn invoice(
    provider_id: String,
    fact: Option<&InvoiceFact>,
    resume_index: u64,
    record: LndRecordBytes,
) -> LndInvoice {
    let amp_set_id = fact.and_then(
        |fact| match crate::projection::lightning::AmpSets::of(fact) {
            crate::projection::lightning::AmpSets::One(set) => Some(set),
            crate::projection::lightning::AmpSets::None
            | crate::projection::lightning::AmpSets::Many => None,
        },
    );
    LndInvoice {
        provider_id: provider_id.into_bytes(),
        payment_hash: fact.map(|fact| fact.payment_hash),
        state: fact.map_or(LndInvoiceState::Open, |fact| invoice_state(fact.status)),
        amount_msat: fact.and_then(|fact| fact.amount.and_then(msat)),
        received_msat: fact.and_then(|fact| msat(fact.amount_received)),
        created_at: fact
            .and_then(|fact| seconds(fact.created_at))
            .unwrap_or_default(),
        settled_at: fact.and_then(|fact| seconds(fact.settled_at)),
        add_index: resume_index,
        amp_set_id,
        amp_payment_address: amp_set_id.and(fact.and_then(|fact| fact.payment_address)),
        htlcs: fact.map_or_else(Vec::new, settled_htlcs),
        record,
    }
}

#[doc = r" The settled HTLCs of an invoice, by the channel each arrived on."]
fn settled_htlcs(fact: &InvoiceFact) -> Vec<LndHtlc> {
    fact.htlcs
        .iter()
        .filter(|htlc| htlc.status == EntityStatus::Complete)
        .filter_map(|htlc| {
            msat(htlc.amount).map(|amount_msat| LndHtlc {
                channel_id: htlc.channel_id.clone().into_bytes(),
                amount_msat,
            })
        })
        .collect()
}

#[doc = r" The succeeded attempts of a payment, by the channel each left through, fees included."]
pub(crate) fn succeeded_htlcs(fact: &PaymentFact) -> Vec<LndHtlc> {
    fact.attempts
        .iter()
        .filter(|attempt| attempt.status == EntityStatus::Complete)
        .filter_map(|attempt| {
            msat(attempt.gross).map(|amount_msat| LndHtlc {
                channel_id: attempt.first_hop_channel.clone().into_bytes(),
                amount_msat,
            })
        })
        .collect()
}

#[doc = "The streams of `counts` that wrote at least one row."]
pub(crate) fn streams_with_rows<S>(
    counts: impl IntoIterator<Item = (S, usize)>,
) -> impl Iterator<Item = S> {
    counts
        .into_iter()
        .filter_map(|(stream, count)| (count > 0).then_some(stream))
}

#[doc = "Adds one committed checkpoint that changed `written` record rows to a sync's running totals."]
pub(crate) fn count_checkpoint(checkpoints: &mut u32, records: &mut u64, written: usize) {
    *checkpoints = checkpoints.saturating_add(1);
    *records = records.saturating_add(u64::try_from(written).unwrap_or(u64::MAX));
}
