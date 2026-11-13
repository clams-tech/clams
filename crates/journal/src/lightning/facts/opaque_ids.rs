#![doc = "Validated opaque identifier newtype tagged per Lightning identifier kind."]
use std::{fmt, marker::PhantomData};

#[doc = r" The identifier tag that distinguishes an [`OpaqueId`]."]
pub trait OpaqueIdTag {
    #[doc = r" The public identifier type name shown by `Debug`."]
    const NAME: &'static str;
    #[doc = r" The identifier label used in validation messages."]
    const LABEL: &'static str;
}

#[doc = r" A source-stable opaque identifier tagged by its identifier kind."]
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpaqueId<Tag> {
    text: String,
    tag: PhantomData<Tag>,
}

impl<Tag> OpaqueId<Tag> {
    #[doc = r" Validates an opaque identifier."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns an error when the value is empty, untrimmed, or contains"]
    #[doc = r" a Unicode control character."]
    pub fn new(value: &str) -> Result<Self, OpaqueIdError<Tag>> {
        let rejection = if value.is_empty() {
            OpaqueIdRejection::Empty
        } else if value.trim() != value {
            OpaqueIdRejection::Untrimmed
        } else if value.chars().any(char::is_control) {
            OpaqueIdRejection::ControlCharacter
        } else {
            return Ok(Self {
                text: value.to_owned(),
                tag: PhantomData,
            });
        };
        Err(OpaqueIdError {
            rejection,
            tag: PhantomData,
        })
    }

    #[doc = r" Returns the opaque identifier text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl<Tag> fmt::Display for OpaqueId<Tag> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.text.fmt(formatter)
    }
}

impl<Tag: OpaqueIdTag> fmt::Debug for OpaqueId<Tag> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple(Tag::NAME).field(&self.text).finish()
    }
}

#[doc = r" Why an opaque identifier was rejected."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpaqueIdRejection {
    #[doc = r" The identifier is empty."]
    Empty,
    #[doc = r" The identifier has leading or trailing whitespace."]
    Untrimmed,
    #[doc = r" The identifier contains a Unicode control character."]
    ControlCharacter,
}

#[doc = r" A validation failure for an [`OpaqueId`] of one identifier kind."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct OpaqueIdError<Tag> {
    rejection: OpaqueIdRejection,
    tag: PhantomData<Tag>,
}

impl<Tag> OpaqueIdError<Tag> {
    #[doc = r" Returns why the identifier was rejected."]
    #[must_use]
    pub const fn rejection(self) -> OpaqueIdRejection {
        self.rejection
    }
}

impl<Tag> fmt::Debug for OpaqueIdError<Tag> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.rejection.fmt(formatter)
    }
}

impl<Tag: OpaqueIdTag> fmt::Display for OpaqueIdError<Tag> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = Tag::LABEL;
        match self.rejection {
            OpaqueIdRejection::Empty => write!(formatter, "{label} must not be empty"),
            OpaqueIdRejection::Untrimmed => {
                write!(
                    formatter,
                    "{label} must not have leading or trailing whitespace"
                )
            }
            OpaqueIdRejection::ControlCharacter => {
                write!(formatter, "{label} must not contain control characters")
            }
        }
    }
}

impl<Tag: OpaqueIdTag> std::error::Error for OpaqueIdError<Tag> {}

#[doc = r" Tags an [`OpaqueId`] as a payment id."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PaymentIdTag {}

impl OpaqueIdTag for PaymentIdTag {
    const NAME: &'static str = "PaymentId";
    const LABEL: &'static str = "payment id";
}

#[doc = r" A source-stable opaque payment id."]
pub type PaymentId = OpaqueId<PaymentIdTag>;

#[doc = r" A validation failure for a payment id."]
pub type PaymentIdError = OpaqueIdError<PaymentIdTag>;

#[doc = r" Tags an [`OpaqueId`] as a payment part id."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PaymentPartIdTag {}

impl OpaqueIdTag for PaymentPartIdTag {
    const NAME: &'static str = "PaymentPartId";
    const LABEL: &'static str = "payment part id";
}

#[doc = r" A source-stable opaque payment part id."]
pub type PaymentPartId = OpaqueId<PaymentPartIdTag>;

#[doc = r" A validation failure for a payment part id."]
pub type PaymentPartIdError = OpaqueIdError<PaymentPartIdTag>;

#[doc = r" Tags an [`OpaqueId`] as a invoice settlement id."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InvoiceIdTag {}

impl OpaqueIdTag for InvoiceIdTag {
    const NAME: &'static str = "InvoiceId";
    const LABEL: &'static str = "invoice settlement id";
}

#[doc = r" A source-stable opaque invoice settlement id."]
pub type InvoiceId = OpaqueId<InvoiceIdTag>;

#[doc = r" A validation failure for a invoice settlement id."]
pub type InvoiceIdError = OpaqueIdError<InvoiceIdTag>;

#[doc = r" Tags an [`OpaqueId`] as a forward id."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ForwardIdTag {}

impl OpaqueIdTag for ForwardIdTag {
    const NAME: &'static str = "ForwardId";
    const LABEL: &'static str = "forward id";
}

#[doc = r" A source-stable opaque forward id."]
pub type ForwardId = OpaqueId<ForwardIdTag>;

#[doc = r" A validation failure for a forward id."]
pub type ForwardIdError = OpaqueIdError<ForwardIdTag>;

#[doc = r" Tags an [`OpaqueId`] as a correlation group id."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CorrelationGroupIdTag {}

impl OpaqueIdTag for CorrelationGroupIdTag {
    const NAME: &'static str = "CorrelationGroupId";
    const LABEL: &'static str = "correlation group id";
}

#[doc = r" A source-stable opaque correlation group id."]
pub type CorrelationGroupId = OpaqueId<CorrelationGroupIdTag>;

#[doc = r" A validation failure for a correlation group id."]
pub type CorrelationGroupIdError = OpaqueIdError<CorrelationGroupIdTag>;

#[doc = r" Tags an [`OpaqueId`] as a settlement link id."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettlementLinkIdTag {}

impl OpaqueIdTag for SettlementLinkIdTag {
    const NAME: &'static str = "SettlementLinkId";
    const LABEL: &'static str = "settlement link id";
}

#[doc = r" A source-stable opaque settlement link id."]
pub type SettlementLinkId = OpaqueId<SettlementLinkIdTag>;

#[doc = r" A validation failure for a settlement link id."]
pub type SettlementLinkIdError = OpaqueIdError<SettlementLinkIdTag>;

#[doc = r" Tags an [`OpaqueId`] as a unresolved settlement endpoint id."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnresolvedEndpointIdTag {}

impl OpaqueIdTag for UnresolvedEndpointIdTag {
    const NAME: &'static str = "UnresolvedEndpointId";
    const LABEL: &'static str = "unresolved settlement endpoint id";
}

#[doc = r" A source-stable opaque unresolved settlement endpoint id."]
pub type UnresolvedEndpointId = OpaqueId<UnresolvedEndpointIdTag>;

#[doc = r" A validation failure for a unresolved settlement endpoint id."]
pub type UnresolvedEndpointIdError = OpaqueIdError<UnresolvedEndpointIdTag>;
