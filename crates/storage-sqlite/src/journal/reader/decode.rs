#![doc = r" Decoding of immutable journal columns into journal and posting values."]

use super::{
    AccountId, Amount, ArtifactError, AssetId, ConnectionId, Decimal, EntrySide, Instrument,
    InstrumentKind, JournalKind, JournalOrigin, LineId, Posting, PostingRole, Timestamp,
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

pub(super) fn decode_timestamp(seconds: i64, nanos: i64) -> Result<Timestamp, ArtifactError> {
    let nanos = u32::try_from(nanos).map_err(ArtifactError::invalid_data_because(
        "invalid timestamp nanoseconds",
    ))?;
    Timestamp::from_timestamp(seconds, nanos)
        .ok_or(ArtifactError::InvalidData("invalid UTC timestamp"))
}
pub(super) fn decode_bytes16(bytes: &[u8]) -> Result<[u8; 16], ArtifactError> {
    <[u8; 16]>::try_from(bytes).map_err(ArtifactError::invalid_data_because("invalid 16-byte UUID"))
}
pub(super) fn decode_i128(bytes: &[u8]) -> Result<i128, ArtifactError> {
    <[u8; 16]>::try_from(bytes)
        .map(i128::from_be_bytes)
        .map_err(ArtifactError::invalid_data_because(
            "amount mantissa is not 16 bytes",
        ))
}
#[doc = "Decodes a posting from the line id at `offset` followed by the account, instrument connection,"]
#[doc = "instrument kind, provider key, asset, side, amount mantissa, precision and role columns."]
pub(crate) fn decode_posting(
    row: &rusqlite::Row<'_>,
    offset: usize,
) -> Result<Posting, ArtifactError> {
    let line_text = row
        .get_ref(offset)
        .and_then(|value| value.as_str().map_err(Into::into))
        .map_err(adapter)?;
    let line_id = LineId::new(line_text)?;
    let account_bytes = blob_ref(row, column(offset, 1))?;
    let instrument = decode_instrument(row, column(offset, 2))?;
    let asset_bytes = blob_ref(row, column(offset, 5))?;
    let account_id = AccountId::try_from_bytes(decode_bytes16(account_bytes)?)?;
    let asset_id = AssetId::try_from_bytes(decode_bytes16(asset_bytes)?)?;
    let side = decode_side(row, column(offset, 6))?;
    let amount = decode_amount(row, column(offset, 7))?;
    let role = decode_role(row, column(offset, 9))?;
    Ok(Posting::new(
        line_id, account_id, instrument, asset_id, side, amount, role,
    ))
}

#[doc = "Decodes an instrument from its connection column at `index` and kind and provider key after it."]
fn decode_instrument(row: &rusqlite::Row<'_>, index: usize) -> Result<Instrument, ArtifactError> {
    let connection_bytes = blob_ref(row, index)?;
    let connection_id = ConnectionId::try_from_bytes(decode_bytes16(connection_bytes)?)?;
    let code = u8::try_from(row.get::<_, i64>(column(index, 1)).map_err(adapter)?).map_err(
        ArtifactError::invalid_data_because("invalid instrument kind"),
    )?;
    let kind = InstrumentKind::from_code(code)
        .ok_or(ArtifactError::InvalidData("unknown instrument kind"))?;
    let provider_key = blob_ref(row, column(index, 2))?;
    Instrument::try_new(connection_id, kind, provider_key).map_err(
        ArtifactError::invalid_data_because("invalid instrument provider key"),
    )
}

fn blob_ref<'row>(row: &'row rusqlite::Row<'_>, index: usize) -> Result<&'row [u8], ArtifactError> {
    row.get_ref(index)
        .and_then(|value| value.as_blob().map_err(Into::into))
        .map_err(adapter)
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
    let mantissa = decode_i128(blob_ref(row, index)?)?;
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
