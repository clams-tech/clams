#![doc = r" Reads of event metadata headers."]

use super::{
    BTreeMap, Connection, Decimal, EventBtcFiatOverride, EventId, EventMetadata, Revision,
    StorageError, Value, decode_i128, map_sql_error, params_from_iter,
};

pub(super) fn read_headers(
    connection: &Connection,
    placeholders: &str,
    values: &[Value],
) -> Result<BTreeMap<String, EventMetadata>, StorageError> {
    let mut records = BTreeMap::<String, EventMetadata>::new();
    let sql = format!(
        "SELECT event_id, revision, note, excluded, btc_fiat_rate_mantissa, btc_fiat_rate_precision, btc_fiat_pair FROM event_metadata WHERE event_id IN ({placeholders}) ORDER BY event_id"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| map_sql_error("preparing event metadata batch", error))?;
    let mut rows = statement
        .query(params_from_iter(values.iter()))
        .map_err(|error| map_sql_error("querying event metadata batch", error))?;
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error("reading event metadata batch", error))?
    {
        let journal_text: String = row
            .get(0)
            .map_err(|error| map_sql_error("decoding event metadata ID", error))?;
        let event_id = EventId::new(&journal_text).map_err(|error| {
            StorageError::Corruption(format!("invalid event metadata identity: {error}"))
        })?;
        let rate_bytes: Option<Vec<u8>> = row
            .get(4)
            .map_err(|error| map_sql_error("decoding journal fiat rate", error))?;
        let precision: Option<u32> = row
            .get(5)
            .map_err(|error| map_sql_error("decoding journal fiat precision", error))?;
        let pair: Option<String> = row
            .get(6)
            .map_err(|error| map_sql_error("decoding journal fiat pair", error))?;
        let btc_fiat_override = match (rate_bytes, precision, pair) {
            (None, None, None) => None,
            (Some(bytes), Some(scale), Some(pair)) if scale <= 28 => Some(EventBtcFiatOverride {
                rate: Decimal::from_i128_with_scale(
                    decode_i128(&bytes, "journal fiat mantissa")?,
                    scale,
                ),
                pair,
            }),
            _ => {
                return Err(StorageError::Corruption(
                    "journal fiat override columns are inconsistent".to_owned(),
                ));
            }
        };
        let record = EventMetadata {
            event_id,
            revision: Revision(
                row.get(1)
                    .map_err(|error| map_sql_error("decoding event metadata revision", error))?,
            ),
            note: row
                .get(2)
                .map_err(|error| map_sql_error("decoding event metadata note", error))?,
            excluded: row
                .get::<_, i64>(3)
                .map_err(|error| map_sql_error("decoding journal exclusion", error))?
                != 0,
            tags: Vec::new(),
            account_adjustments: Vec::new(),
            btc_fiat_override,
        };
        records.insert(journal_text, record);
    }
    drop(rows);
    drop(statement);
    Ok(records)
}
