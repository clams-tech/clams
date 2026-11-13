#![doc = r" Decoding of immutable journal columns into journal and posting values."]

use super::{
    AccountId, Amount, ArtifactError, AssetId, ConnectionId, DateTime, Decimal, EntrySide,
    JournalKind, JournalOrigin, LineId, Posting, PostingRole, Utc, Uuid,
};
use crate::codec::column;

pub(super) fn decode_kind(kind: String) -> Result<JournalKind, ArtifactError> {
    JournalKind::new(kind).map_err(ArtifactError::invalid_data_because(
        "invalid immutable journal kind",
    ))
}

pub(super) fn decode_origin(
    entity_id: String,
    kind: String,
) -> Result<JournalOrigin, ArtifactError> {
    JournalOrigin::new(entity_id, kind).map_err(ArtifactError::invalid_data_because(
        "invalid immutable journal origin",
    ))
}

pub(super) fn decode_timestamp(seconds: i64, nanos: i64) -> Result<DateTime<Utc>, ArtifactError> {
    let nanos = u32::try_from(nanos).map_err(ArtifactError::invalid_data_because(
        "invalid timestamp nanoseconds",
    ))?;
    DateTime::from_timestamp(seconds, nanos)
        .ok_or(ArtifactError::InvalidData("invalid UTC timestamp"))
}
pub(super) fn decode_uuid(bytes: &[u8]) -> Result<Uuid, ArtifactError> {
    Uuid::from_slice(bytes).map_err(ArtifactError::invalid_data_because("invalid UUID bytes"))
}
pub(super) fn decode_i128(bytes: &[u8]) -> Result<i128, ArtifactError> {
    <[u8; 16]>::try_from(bytes)
        .map(i128::from_be_bytes)
        .map_err(ArtifactError::invalid_data_because(
            "amount mantissa is not 16 bytes",
        ))
}
pub(crate) fn decode_posting(
    row: &rusqlite::Row<'_>,
    offset: usize,
) -> Result<Posting, ArtifactError> {
    let line_id = LineId::new(&row.get::<_, String>(offset).map_err(adapter)?)?;
    let account_bytes = row.get::<_, Vec<u8>>(column(offset, 1)).map_err(adapter)?;
    let connection_bytes = row.get::<_, Vec<u8>>(column(offset, 2)).map_err(adapter)?;
    let asset_bytes = row.get::<_, Vec<u8>>(column(offset, 3)).map_err(adapter)?;
    let account_id = AccountId::try_from(decode_uuid(&account_bytes)?)?;
    let connection_id = ConnectionId::try_from(decode_uuid(&connection_bytes)?)?;
    let asset_id = AssetId::try_from(decode_uuid(&asset_bytes)?)?;
    let side = decode_side(row, column(offset, 4))?;
    let amount = decode_amount(row, column(offset, 5))?;
    let role = decode_role(row, column(offset, 7))?;
    Ok(Posting::new(
        line_id,
        account_id,
        connection_id,
        asset_id,
        side,
        amount,
        role,
    ))
}
pub(super) fn decode_side(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> Result<EntrySide, ArtifactError> {
    match row.get::<_, i64>(index).map_err(adapter)? {
        0 => Ok(EntrySide::Debit),
        1 => Ok(EntrySide::Credit),
        _ => Err(ArtifactError::InvalidData("invalid posting side")),
    }
}

#[doc = "Decodes an amount from its mantissa column at `index` and precision column at `index + 1`."]
pub(super) fn decode_amount(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> Result<Amount, ArtifactError> {
    let mantissa = decode_i128(&row.get::<_, Vec<u8>>(index).map_err(adapter)?)?;
    let precision = u8::try_from(row.get::<_, i64>(column(index, 1)).map_err(adapter)?)
        .map_err(ArtifactError::amount)?;
    let decimal = Decimal::try_from_i128_with_scale(mantissa, u32::from(precision))
        .map_err(ArtifactError::amount)?;
    Amount::new(decimal, precision).map_err(ArtifactError::amount)
}

pub(super) fn decode_role(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> Result<PostingRole, ArtifactError> {
    match row.get::<_, i64>(index).map_err(adapter)? {
        0 => Ok(PostingRole::General),
        1 => Ok(PostingRole::Fee),
        _ => Err(ArtifactError::InvalidData("invalid posting role")),
    }
}

pub(super) fn adapter(error: rusqlite::Error) -> ArtifactError {
    ArtifactError::adapter("reading journal generation", error)
}
