#![doc = "NWC `list_transactions` requests and page decoding."]

use super::{NwcConnectionError, config::PAGE_SIZE, types::Traversal};
use crate::cause::because;
use clams_source::{
    NwcListRecord, NwcPaymentDirection, NwcPaymentState, decode_nwc_list_records,
    nwc::ListTransactionsRequest,
};
use clams_storage_sqlite::{NwcDirection, NwcState, NwcTransaction};

pub(super) struct DecodedPage {
    pub(super) transactions: Vec<NwcTransaction>,
    pub(super) fills_limit: bool,
}

pub(super) fn request(
    traversal: &Traversal,
) -> Result<ListTransactionsRequest, NwcConnectionError> {
    ListTransactionsRequest::new(traversal.from, traversal.until, PAGE_SIZE, traversal.skip)
        .map_err(because(NwcConnectionError::InvalidConfiguration))
}

pub(super) fn decode(
    request: ListTransactionsRequest,
    body: &[u8],
) -> Result<DecodedPage, NwcConnectionError> {
    let records = decode_nwc_list_records(request, body)
        .map_err(because(NwcConnectionError::InvalidResponse))?
        .ok_or(NwcConnectionError::InvalidResponse)?;
    let fills_limit = records.len() >= usize::from(PAGE_SIZE);
    Ok(DecodedPage {
        transactions: records.into_iter().map(transaction).collect(),
        fills_limit,
    })
}

fn transaction(record: NwcListRecord) -> NwcTransaction {
    let fact = record.fact;
    NwcTransaction {
        provider_id: fact.transaction_id.into_bytes(),
        direction: match fact.direction {
            NwcPaymentDirection::Incoming => NwcDirection::Incoming,
            NwcPaymentDirection::Outgoing => NwcDirection::Outgoing,
            NwcPaymentDirection::Unsupported(_) => NwcDirection::Unsupported,
        },
        state: match fact.state {
            NwcPaymentState::Pending => NwcState::Pending,
            NwcPaymentState::Accepted => NwcState::Accepted,
            NwcPaymentState::Settled => NwcState::Settled,
            NwcPaymentState::Failed => NwcState::Failed,
            NwcPaymentState::Expired => NwcState::Expired,
            NwcPaymentState::Canceled => NwcState::Canceled,
            NwcPaymentState::Unsupported(_) => NwcState::Unsupported,
        },
        payment_hash: fact.payment_hash,
        amount_msat: fact.amount_msat,
        fees_paid_msat: fact.fees_paid_msat,
        created_at: fact.created_at,
        settled_at: fact.settled_at,
        record: record.original,
    }
}
