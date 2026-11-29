#![doc = r" Reads of event metadata headers."]

use super::{
    BTreeMap, Connection, CustodialFeePayer, Decimal, EventBtcFiatOverride, EventCustody, EventId,
    EventMetadata, EventTaxTreatment, Revision, StorageError, Value, decode_account,
    decode_datetime, decode_i128, map_sql_error, params_from_iter,
};
use rusqlite::Row;

pub(super) fn read_headers(
    connection: &Connection,
    placeholders: &str,
    values: &[Value],
) -> Result<BTreeMap<String, EventMetadata>, StorageError> {
    let mut records = BTreeMap::<String, EventMetadata>::new();
    let sql = format!(
        "SELECT event_id, revision, note, excluded, btc_fiat_rate_mantissa, btc_fiat_rate_precision, btc_fiat_pair, tax_treatment, carryover_basis_mantissa, carryover_basis_precision, carryover_pair, carryover_acquired_seconds, carryover_acquired_nanos, carryover_loss_basis_mantissa, carryover_loss_basis_precision, custody_asset_account, custody_liability_account, custody_fee_payer FROM event_metadata WHERE event_id IN ({placeholders}) ORDER BY event_id"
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
        let btc_fiat_override = decode_fiat_override(row)?;
        let tax_treatment = decode_tax_treatment(row)?;
        let custody = decode_custody(row)?;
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
            tax_treatment,
            custody,
        };
        records.insert(journal_text, record);
    }
    drop(rows);
    drop(statement);
    Ok(records)
}

fn decode_custody(row: &Row<'_>) -> Result<Option<EventCustody>, StorageError> {
    let asset: Option<Vec<u8>> = row
        .get(15)
        .map_err(|error| map_sql_error("decoding event custody asset account", error))?;
    let liability: Option<Vec<u8>> = row
        .get(16)
        .map_err(|error| map_sql_error("decoding event custody liability account", error))?;
    let fee_payer: Option<String> = row
        .get(17)
        .map_err(|error| map_sql_error("decoding event custody fee payer", error))?;
    match (asset, liability, fee_payer) {
        (None, None, None) => Ok(None),
        (Some(asset_bytes), Some(liability_bytes), Some(payer)) => {
            let fee_payer = match payer.as_str() {
                "custodial" => CustodialFeePayer::Custodial,
                "owner" => CustodialFeePayer::Owner,
                _ => {
                    return Err(StorageError::Corruption(
                        "unknown event custody fee payer stored in event_metadata".to_owned(),
                    ));
                }
            };
            Ok(Some(EventCustody {
                asset_account: decode_account(&asset_bytes)?,
                liability_account: decode_account(&liability_bytes)?,
                fee_payer,
            }))
        }
        _ => Err(StorageError::Corruption(
            "event custody columns are inconsistent".to_owned(),
        )),
    }
}

fn decode_fiat_override(row: &Row<'_>) -> Result<Option<EventBtcFiatOverride>, StorageError> {
    let rate_bytes: Option<Vec<u8>> = row
        .get(4)
        .map_err(|error| map_sql_error("decoding journal fiat rate", error))?;
    let precision: Option<u32> = row
        .get(5)
        .map_err(|error| map_sql_error("decoding journal fiat precision", error))?;
    let pair: Option<String> = row
        .get(6)
        .map_err(|error| map_sql_error("decoding journal fiat pair", error))?;
    match (rate_bytes, precision, pair) {
        (None, None, None) => Ok(None),
        (Some(bytes), Some(scale), Some(pair)) if scale <= 28 => Ok(Some(EventBtcFiatOverride {
            rate: Decimal::from_i128_with_scale(
                decode_i128(&bytes, "journal fiat mantissa")?,
                scale,
            ),
            pair,
        })),
        _ => Err(StorageError::Corruption(
            "journal fiat override columns are inconsistent".to_owned(),
        )),
    }
}

fn decode_tax_treatment(row: &Row<'_>) -> Result<Option<EventTaxTreatment>, StorageError> {
    let kind: Option<String> = row
        .get(7)
        .map_err(|error| map_sql_error("decoding event tax treatment", error))?;
    let Some(kind) = kind else {
        return Ok(None);
    };
    match kind.as_str() {
        "non_realization" => Ok(Some(EventTaxTreatment::NonRealization)),
        "write_off" => Ok(Some(EventTaxTreatment::WriteOff)),
        "carryover_basis" => decode_carryover(row).map(Some),
        _ => Err(StorageError::Corruption(
            "unknown event tax treatment stored in event_metadata".to_owned(),
        )),
    }
}

fn decode_carryover(row: &Row<'_>) -> Result<EventTaxTreatment, StorageError> {
    let basis_bytes: Option<Vec<u8>> = row
        .get(8)
        .map_err(|error| map_sql_error("decoding carryover basis mantissa", error))?;
    let basis_scale: Option<u32> = row
        .get(9)
        .map_err(|error| map_sql_error("decoding carryover basis scale", error))?;
    let pair: Option<String> = row
        .get(10)
        .map_err(|error| map_sql_error("decoding carryover pair", error))?;
    let seconds: Option<i64> = row
        .get(11)
        .map_err(|error| map_sql_error("decoding carryover acquired seconds", error))?;
    let nanos: Option<u32> = row
        .get(12)
        .map_err(|error| map_sql_error("decoding carryover acquired nanos", error))?;
    let (Some(bytes), Some(scale), Some(pair), Some(seconds), Some(nanos)) =
        (basis_bytes, basis_scale, pair, seconds, nanos)
    else {
        return Err(StorageError::Corruption(
            "carryover tax treatment columns are incomplete".to_owned(),
        ));
    };
    if scale > 28 {
        return Err(StorageError::Corruption(
            "carryover basis scale exceeds 28".to_owned(),
        ));
    }
    let basis = Decimal::from_i128_with_scale(decode_i128(&bytes, "carryover basis")?, scale);
    let acquired_at = decode_datetime(seconds, nanos, "carryover acquisition time")?;
    let loss_bytes: Option<Vec<u8>> = row
        .get(13)
        .map_err(|error| map_sql_error("decoding carryover loss basis mantissa", error))?;
    let loss_scale: Option<u32> = row
        .get(14)
        .map_err(|error| map_sql_error("decoding carryover loss basis scale", error))?;
    let loss_basis = match (loss_bytes, loss_scale) {
        (None, None) => None,
        (Some(bytes), Some(scale)) if scale <= 28 => Some(Decimal::from_i128_with_scale(
            decode_i128(&bytes, "carryover loss basis")?,
            scale,
        )),
        _ => {
            return Err(StorageError::Corruption(
                "carryover loss basis columns are inconsistent".to_owned(),
            ));
        }
    };
    Ok(EventTaxTreatment::CarryoverBasis {
        basis,
        pair,
        acquired_at,
        loss_basis,
    })
}
