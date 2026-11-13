#![doc = "LND payment pages."]
use super::offset_page::{OffsetPage, OffsetRecord, decode_offset_page};
use super::{DecodeError, PaymentPageRequest, page};

#[doc = r" Marks payment objects in an LND index-paged response."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentKind {}

#[doc = r" A structurally checked page in LND's payment-index domain."]
pub type PaymentPage<'a> = OffsetPage<PaymentPageRecord<'a>>;

#[doc = r" One exact original payment object and its source-native identity."]
pub type PaymentPageRecord<'a> = OffsetRecord<'a, PaymentKind>;

impl PaymentPageRecord<'_> {
    #[doc = r" Positive native payment identity and traversal position."]
    #[must_use]
    pub const fn payment_index(&self) -> u64 {
        self.index()
    }
}

pub(super) fn decode(
    bytes: &[u8],
    request: PaymentPageRequest,
) -> Result<PaymentPage<'_>, DecodeError> {
    decode_offset_page(
        bytes,
        request.index_offset(),
        request.limit(),
        page::PageSpec {
            array_field: "payments",
            identity_field: "payment_index",
            expected: "an LND ListPayments response object",
        },
    )
}
