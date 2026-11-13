#![doc = r" Canonical field order for retained invoice and payment rows, so equal facts give equal bytes."]

use super::model::{ChannelRecord, DecodeError, InvoiceRecord, PaymentRecord};
use crate::Cause;
use prost::encoding::{WireType, decode_key, decode_varint, encode_key, encode_varint};

struct Schema {
    dropped: &'static [u32],
    maps: &'static [u32],
    nested: &'static [(u32, &'static Schema)],
}

static OPEN_CHANNEL: Schema = Schema {
    dropped: &[23, 24],
    maps: &[],
    nested: &[],
};
static HOP: Schema = Schema {
    dropped: &[],
    maps: &[11],
    nested: &[],
};
static ROUTE: Schema = Schema {
    dropped: &[],
    maps: &[],
    nested: &[(4, &HOP)],
};
static ATTEMPT: Schema = Schema {
    dropped: &[],
    maps: &[],
    nested: &[(2, &ROUTE)],
};
static PAYMENT: Schema = Schema {
    dropped: &[],
    maps: &[17],
    nested: &[(14, &ATTEMPT)],
};
static INVOICE_HTLC: Schema = Schema {
    dropped: &[],
    maps: &[9],
    nested: &[],
};
static INVOICE: Schema = Schema {
    dropped: &[],
    maps: &[24, 28],
    nested: &[(22, &INVOICE_HTLC)],
};

fn invalid() -> DecodeError {
    DecodeError::InvalidWire(Cause::Rejected)
}

fn wire(error: prost::DecodeError) -> DecodeError {
    DecodeError::InvalidWire(Cause::from(error))
}

fn skip(rest: &mut &[u8], width: usize) -> Result<(), DecodeError> {
    *rest = rest.get(width..).ok_or_else(invalid)?;
    Ok(())
}

fn field(rest: &mut &[u8], schema: &Schema) -> Result<Option<(u32, bool, Vec<u8>)>, DecodeError> {
    let start = *rest;
    let (number, wire_type) = decode_key(rest).map_err(wire)?;
    let mut payload = None;
    match wire_type {
        WireType::Varint => {
            decode_varint(rest).map_err(wire)?;
        }
        WireType::SixtyFourBit => skip(rest, 8)?,
        WireType::ThirtyTwoBit => skip(rest, 4)?,
        WireType::LengthDelimited => {
            let len = usize::try_from(decode_varint(rest).map_err(wire)?)
                .map_err(|error| DecodeError::InvalidWire(Cause::from(error)))?;
            let (body, tail) = rest.split_at_checked(len).ok_or_else(invalid)?;
            *rest = tail;
            payload = Some(body);
        }
        WireType::StartGroup | WireType::EndGroup => return Err(invalid()),
    }
    if schema.dropped.contains(&number) {
        return Ok(None);
    }
    let is_map = schema.maps.contains(&number);
    let nested = schema.nested.iter().find(|(n, _)| *n == number);
    let (Some(body), Some((_, child))) = (payload, nested) else {
        let consumed = start.len().saturating_sub(rest.len());
        let raw = start.get(..consumed).ok_or_else(invalid)?;
        return Ok(Some((number, is_map, raw.to_vec())));
    };
    let body = canonical(body, child)?;
    let mut encoded = Vec::with_capacity(body.len().saturating_add(11));
    encode_key(number, WireType::LengthDelimited, &mut encoded);
    let len =
        u64::try_from(body.len()).map_err(|error| DecodeError::InvalidWire(Cause::from(error)))?;
    encode_varint(len, &mut encoded);
    encoded.extend_from_slice(&body);
    Ok(Some((number, false, encoded)))
}

fn canonical(bytes: &[u8], schema: &Schema) -> Result<Vec<u8>, DecodeError> {
    let mut rest = bytes;
    let mut fields = Vec::new();
    while !rest.is_empty() {
        fields.extend(field(&mut rest, schema)?);
    }
    fields.sort_by(|a, b| {
        a.0.cmp(&b.0).then_with(|| {
            if a.1 {
                a.2.cmp(&b.2)
            } else {
                std::cmp::Ordering::Equal
            }
        })
    });
    Ok(fields.into_iter().flat_map(|(_, _, bytes)| bytes).collect())
}

impl InvoiceRecord<'_> {
    #[doc = r" The row bytes with fields in number order and map entries sorted, because LND"]
    #[doc = r" marshals protobuf maps in a different order on every call."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`DecodeError`] when the row bytes are not a well-formed protobuf message."]
    pub fn canonical(&self) -> Result<Vec<u8>, DecodeError> {
        canonical(self.original, &INVOICE)
    }
}

impl PaymentRecord<'_> {
    #[doc = r" The row bytes with fields in number order and map entries sorted, because LND"]
    #[doc = r" marshals protobuf maps in a different order on every call."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`DecodeError`] when the row bytes are not a well-formed protobuf message."]
    pub fn canonical(&self) -> Result<Vec<u8>, DecodeError> {
        canonical(self.original, &PAYMENT)
    }
}

impl ChannelRecord<'_> {
    #[doc = r" The open-channel row bytes without `lifetime` and `uptime`, which are monitoring"]
    #[doc = r" clock counters that grow every second and are not facts about the channel."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`DecodeError`] when the row bytes are not a well-formed protobuf message."]
    pub fn canonical_open(&self) -> Result<Vec<u8>, DecodeError> {
        canonical(self.original, &OPEN_CHANNEL)
    }
}
