#![doc = r" `ListPaymentsResponse` page decoding in LND's payment-index domain."]

use super::model::{DecodeError, PaymentPage, PaymentRecord};
use super::page::{ListSpec, indexed_page};
use crate::lnd_rest::PaymentPageRequest;
use lnd_rs::proto::lnrpc::Payment;

#[doc = r" `ListPaymentsResponse` non-repeated fields."]
const LIST_PAYMENT_SCALARS: &[u32] = &[2, 3, 4];
#[doc = r" `ListPaymentsResponse.first_index_offset` field number."]
const PAYMENT_FIRST: u32 = 2;
#[doc = r" `ListPaymentsResponse.last_index_offset` field number."]
const PAYMENT_LAST: u32 = 3;
#[doc = r" `Payment` non-repeated fields."]
pub(crate) const PAYMENT_SCALARS: &[u32] = &[1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16];

#[doc = r" Decodes one payment page envelope and its exact nested payment rows."]
pub(super) fn payment_page(
    bytes: &[u8],
    request: PaymentPageRequest,
) -> Result<PaymentPage<'_>, DecodeError> {
    indexed_page::<Payment, _>(
        &ListSpec {
            envelope_scalars: LIST_PAYMENT_SCALARS,
            first_field: PAYMENT_FIRST,
            last_field: PAYMENT_LAST,
            row_scalars: PAYMENT_SCALARS,
        },
        bytes,
        request.index_offset(),
        usize::from(request.limit()),
        |row| row.payment_index,
        |original, payment_index| PaymentRecord {
            original,
            payment_index,
        },
    )
}
