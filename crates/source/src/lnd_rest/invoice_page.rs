#![doc = "LND invoice pages."]
use super::offset_page::{OffsetPage, OffsetRecord, decode_offset_page};
use super::{DecodeError, InvoicePageRequest, page};

#[doc = r" Marks invoice objects in an LND index-paged response."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvoiceKind {}

#[doc = r" A structurally checked page in LND's invoice-index domain."]
pub type InvoicePage<'a> = OffsetPage<InvoicePageRecord<'a>>;

#[doc = r" One exact original invoice object and its source-native identity."]
pub type InvoicePageRecord<'a> = OffsetRecord<'a, InvoiceKind>;

impl InvoicePageRecord<'_> {
    #[doc = r" Positive native invoice identity and traversal position."]
    #[must_use]
    pub const fn add_index(&self) -> u64 {
        self.index()
    }
}

pub(super) fn decode(
    bytes: &[u8],
    request: InvoicePageRequest,
) -> Result<InvoicePage<'_>, DecodeError> {
    decode_offset_page(
        bytes,
        request.index_offset(),
        request.limit(),
        page::PageSpec {
            array_field: "invoices",
            identity_field: "add_index",
            expected: "an LND ListInvoices response object",
        },
    )
}
