#![doc = r" Bounded field-by-field protobuf wire walking shared by all envelopes."]

use super::model::DecodeError;
use crate::Cause;
use prost::encoding::WireType;

#[doc = r" Scan failures, closed to redacted decode errors."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScanError {
    #[doc = r" Malformed wire format or unsupported encoding for this profile."]
    InvalidWire(Cause),
    #[doc = r" A non-repeated field occurred more than once."]
    DuplicateField,
}

impl From<ScanError> for Cause {
    fn from(error: ScanError) -> Self {
        match error {
            ScanError::InvalidWire(cause) => cause,
            ScanError::DuplicateField => Self::Rejected,
        }
    }
}

impl From<ScanError> for DecodeError {
    fn from(error: ScanError) -> Self {
        match error {
            ScanError::InvalidWire(cause) => Self::InvalidWire(cause),
            ScanError::DuplicateField => Self::DuplicateField,
        }
    }
}

#[doc = r" One exact protobuf field observed while walking an envelope or record."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldValue<'a> {
    #[doc = r" A varint field value."]
    Varint(u64),
    #[doc = r" A fixed-width (32-bit or 64-bit) field value, not modeled by this profile."]
    Fixed,
    #[doc = r" The exact length-delimited payload bytes."]
    Bytes(&'a [u8]),
}

impl<'a> FieldValue<'a> {
    #[doc = r" The exact payload bytes if this is a length-delimited field."]
    pub(crate) const fn as_bytes(self) -> Option<&'a [u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            Self::Varint(_) | Self::Fixed => None,
        }
    }

    #[doc = r" The varint value if this is a varint field."]
    pub(crate) const fn as_varint(self) -> Option<u64> {
        match self {
            Self::Varint(value) => Some(value),
            Self::Bytes(_) | Self::Fixed => None,
        }
    }
}

#[doc = r" Walks one message's exact bytes field by field with prost encoding"]
#[doc = r" helpers."]
#[doc = r""]
#[doc = r" Unknown field numbers are accepted and consumed without content checks, so"]
#[doc = r" future fields stay preserved in the borrowed bytes. Every number in"]
#[doc = r" `non_repeated` may occur at most once. Fixed-width fields (32-bit and"]
#[doc = r" 64-bit) are consumed as opaque values of their exact wire width; group"]
#[doc = r" wire types are malformed for this lnrpc surface and rejected. A known"]
#[doc = r" field declared with the wrong wire type is still rejected by the caller's"]
#[doc = r" generated lnrpc decoder."]
pub(crate) fn scan<'a, V, E>(
    bytes: &'a [u8],
    non_repeated: &'static [u32],
    mut visit: V,
) -> Result<(), E>
where
    V: FnMut(u32, FieldValue<'a>) -> Result<(), E>,
    E: From<ScanError>,
{
    let mut rest = bytes;
    let mut seen = Vec::new();
    while !rest.is_empty() {
        let (number, wire_type) = prost::encoding::decode_key(&mut rest)
            .map_err(|error| E::from(ScanError::InvalidWire(Cause::from(error))))?;
        let value = match wire_type {
            WireType::Varint => {
                let value = prost::encoding::decode_varint(&mut rest)
                    .map_err(|error| E::from(ScanError::InvalidWire(Cause::from(error))))?;
                FieldValue::Varint(value)
            }
            WireType::SixtyFourBit => {
                let Some(tail) = rest.get(8..) else {
                    return Err(E::from(ScanError::InvalidWire(Cause::Rejected)));
                };
                rest = tail;
                FieldValue::Fixed
            }
            WireType::ThirtyTwoBit => {
                let Some(tail) = rest.get(4..) else {
                    return Err(E::from(ScanError::InvalidWire(Cause::Rejected)));
                };
                rest = tail;
                FieldValue::Fixed
            }
            WireType::LengthDelimited => {
                let len = prost::encoding::decode_varint(&mut rest)
                    .map_err(|error| E::from(ScanError::InvalidWire(Cause::from(error))))?;
                let len = usize::try_from(len)
                    .map_err(|error| E::from(ScanError::InvalidWire(Cause::from(error))))?;
                let Some((payload, tail)) = rest.split_at_checked(len) else {
                    return Err(E::from(ScanError::InvalidWire(Cause::Rejected)));
                };
                rest = tail;
                FieldValue::Bytes(payload)
            }
            WireType::StartGroup | WireType::EndGroup => {
                return Err(E::from(ScanError::InvalidWire(Cause::Rejected)));
            }
        };
        if non_repeated.contains(&number) {
            if seen.contains(&number) {
                return Err(E::from(ScanError::DuplicateField));
            }
            seen.push(number);
        }
        visit(number, value)?;
    }
    Ok(())
}
