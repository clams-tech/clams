#![doc = "Decoding of created-index Core Lightning history pages."]
use super::{
    CreatedPage, CreatedPageRecord, CreatedPageRequest, DecodeError, PageRecord, UpdatedPage,
    UpdatedPageRequest,
};
use crate::Cause;
use crate::native_json;
use crate::raw_records::{RawRecords, from_exact, records_object};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Invoices,
    Forwards,
    SendPays,
}

#[derive(Clone, Copy)]
pub(super) enum CreatedKind {
    ChannelMoves,
    ChainMoves,
}

pub(super) fn decode_created(
    bytes: &[u8],
    kind: CreatedKind,
    request: CreatedPageRequest,
) -> Result<CreatedPage<'_>, DecodeError> {
    let field = match kind {
        CreatedKind::ChannelMoves => "channelmoves",
        CreatedKind::ChainMoves => "chainmoves",
    };
    let raw = raw_page(bytes, field, usize::from(request.limit()))?;
    let mut next_start = request.start();
    let fills_limit = raw.records.len() == usize::from(request.limit());
    let records = raw
        .records
        .into_iter()
        .map(|raw| {
            let original = raw.get().as_bytes();
            let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
            let created_index = object
                .get("created_index")
                .and_then(Value::as_u64)
                .filter(|index| *index > 0)
                .ok_or(DecodeError::InvalidIdentity(Cause::Rejected))?;
            if created_index < next_start {
                return Err(DecodeError::InvalidOrder);
            }
            next_start = created_index
                .checked_add(1)
                .ok_or(DecodeError::CursorExhausted)?;
            Ok(CreatedPageRecord {
                original,
                created_index,
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(CreatedPage {
        records,
        next_start,
        fills_limit,
    })
}

pub(super) fn decode(
    bytes: &[u8],
    kind: Kind,
    request: UpdatedPageRequest,
) -> Result<UpdatedPage<'_>, DecodeError> {
    let field = match kind {
        Kind::Invoices => "invoices",
        Kind::Forwards => "forwards",
        Kind::SendPays => "payments",
    };
    let raw = raw_page(bytes, field, usize::from(request.limit()))?;
    let mut next_start = request.start();
    let mut identities = BTreeSet::new();
    let fills_limit = raw.records.len() == usize::from(request.limit());
    let mut records = Vec::with_capacity(raw.records.len());
    for raw in raw.records {
        let original = raw.get().as_bytes();
        let object = native_json::object(original).map_err(DecodeError::InvalidJson)?;
        let created_index = object
            .get("created_index")
            .and_then(Value::as_u64)
            .filter(|index| *index > 0)
            .ok_or(DecodeError::InvalidIdentity(Cause::Rejected))?;
        if !identities.insert(created_index) {
            return Err(DecodeError::InvalidIdentity(Cause::Rejected));
        }
        let updated_index = object
            .get("updated_index")
            .and_then(Value::as_u64)
            .ok_or(DecodeError::InvalidOrder)?;
        if updated_index < next_start {
            return Err(DecodeError::InvalidOrder);
        }
        if matches!(kind, Kind::Forwards)
            && object.get("status").and_then(Value::as_str) != Some("settled")
        {
            return Err(DecodeError::InvalidField(Cause::Rejected));
        }
        next_start = updated_index
            .checked_add(1)
            .ok_or(DecodeError::CursorExhausted)?;
        records.push(PageRecord {
            original,
            created_index,
            updated_index,
        });
    }
    Ok(UpdatedPage {
        records,
        next_start,
        fills_limit,
    })
}

pub(super) fn raw_page<'a>(
    bytes: &'a [u8],
    field: &'static str,
    limit: usize,
) -> Result<RawRecords<'a>, DecodeError> {
    let raw = from_exact(
        bytes,
        records_object(field, limit, "a Core Lightning page object"),
    )
    .map_err(DecodeError::InvalidJson)?;
    if raw.too_large {
        return Err(DecodeError::PageTooLarge);
    }
    Ok(raw)
}
