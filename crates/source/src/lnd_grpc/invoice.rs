#![doc = r" `ListInvoiceResponse` page decoding in LND's add-index domain."]

use super::model::{DecodeError, InvoicePage, InvoiceRecord};
use super::page::{ListSpec, indexed_page};
use crate::lnd_rest::InvoicePageRequest;
use lnd_rs::proto::lnrpc::Invoice;

#[doc = r" `ListInvoiceResponse` non-repeated fields."]
const LIST_INVOICE_SCALARS: &[u32] = &[2, 3];
#[doc = r" `ListInvoiceResponse.last_index_offset` field number."]
const INVOICE_LAST: u32 = 2;
#[doc = r" `ListInvoiceResponse.first_index_offset` field number."]
const INVOICE_FIRST: u32 = 3;
#[doc = r" `Invoice` non-repeated fields."]
pub(crate) const INVOICE_SCALARS: &[u32] = &[
    1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 15, 16, 17, 18, 19, 20, 21, 23, 25, 26, 27, 29, 30,
];

#[doc = r" Decodes one invoice page envelope and its exact nested invoice rows."]
pub(super) fn invoice_page(
    bytes: &[u8],
    request: InvoicePageRequest,
) -> Result<InvoicePage<'_>, DecodeError> {
    indexed_page::<Invoice, _>(
        &ListSpec {
            envelope_scalars: LIST_INVOICE_SCALARS,
            first_field: INVOICE_FIRST,
            last_field: INVOICE_LAST,
            row_scalars: INVOICE_SCALARS,
        },
        bytes,
        request.index_offset(),
        usize::from(request.limit()),
        |row| row.add_index,
        |original, add_index| InvoiceRecord {
            original,
            add_index,
        },
    )
}
