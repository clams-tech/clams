#![doc = r" Asset records stored as typed `catalogue_assets` columns and typed reference rows."]

use clams_ledger::{Decimal, Revision};
use rusqlite::{Connection, Row, Transaction, params};

use super::{RecordTable, column, parsed, unknown_token, uuid_id};
use crate::api::StorageError;
use crate::api::catalogue::{
    AssetClass, AssetDefinition, AssetIssuer, AssetRecord, AssetReference, ValuationPolicy,
};
use crate::codec::{asset_blob, map_sql_error};

mod references;

use references::reference_columns;

#[doc = r" The asset columns and their decoder, which also reads the asset's reference rows."]
pub(crate) const ASSETS: RecordTable<AssetRecord> = RecordTable {
    table: "catalogue_assets",
    columns: "id,code,label,unit,precision,display_precision,class,valuation,valuation_asset,valuation_value,issuer_code,issuer_name,revision",
    decode,
    attach: Some(references::attach),
};

fn class(token: &str) -> Result<AssetClass, StorageError> {
    Ok(match token {
        "bitcoin" => AssetClass::Bitcoin,
        "fiat" => AssetClass::Fiat,
        "stablecoin" => AssetClass::Stablecoin,
        "commodity" => AssetClass::Commodity,
        "equity" => AssetClass::Equity,
        "bond" => AssetClass::Bond,
        "other" => AssetClass::Other,
        other => return Err(unknown_token("asset class", other)),
    })
}

#[doc = r" The valuation token and its optional asset and exact decimal operands."]
fn valuation_columns(policy: &ValuationPolicy) -> (&'static str, Option<[u8; 16]>, Option<String>) {
    match policy {
        ValuationPolicy::NativeFiat => ("native_fiat", None, None),
        ValuationPolicy::FixedQuote { asset, value } => (
            "fixed_quote",
            Some(asset_blob(*asset)),
            Some(value.to_string()),
        ),
        ValuationPolicy::RateLookup => ("rate_lookup", None, None),
        ValuationPolicy::RateAlias { base, ratio } => (
            "rate_alias",
            Some(asset_blob(*base)),
            Some(ratio.to_string()),
        ),
        ValuationPolicy::Unsupported => ("unsupported", None, None),
    }
}

fn operands(row: &Row<'_>) -> Result<(clams_ledger::AssetId, Decimal), StorageError> {
    let asset = uuid_id(row, "valuation_asset", "valuation asset")?;
    let value: String = column(row, "valuation_value")?;
    let value = Decimal::from_str_exact(&value)
        .map_err(StorageError::corrupt_because("invalid valuation decimal"))?;
    Ok((asset, value))
}

fn valuation(row: &Row<'_>) -> Result<ValuationPolicy, StorageError> {
    let token: String = column(row, "valuation")?;
    Ok(match token.as_str() {
        "native_fiat" => ValuationPolicy::NativeFiat,
        "fixed_quote" => {
            let (asset, value) = operands(row)?;
            ValuationPolicy::FixedQuote { asset, value }
        }
        "rate_lookup" => ValuationPolicy::RateLookup,
        "rate_alias" => {
            let (base, ratio) = operands(row)?;
            ValuationPolicy::RateAlias { base, ratio }
        }
        "unsupported" => ValuationPolicy::Unsupported,
        other => return Err(unknown_token("asset valuation policy", other)),
    })
}

fn issuer(row: &Row<'_>) -> Result<Option<AssetIssuer>, StorageError> {
    let code: Option<String> = column(row, "issuer_code")?;
    let name: Option<String> = column(row, "issuer_name")?;
    match (code, name) {
        (Some(code), Some(name)) => Ok(Some(AssetIssuer { code, name })),
        (None, None) => Ok(None),
        (Some(_), None) | (None, Some(_)) => Err(StorageError::Corruption(
            "asset issuer needs both a code and a name".to_owned(),
        )),
    }
}

fn decode(row: &Row<'_>) -> Result<AssetRecord, StorageError> {
    Ok(AssetRecord {
        definition: AssetDefinition {
            id: uuid_id(row, "id", "asset")?,
            code: column(row, "code")?,
            label: column(row, "label")?,
            unit: parsed(row, "unit", "invalid asset unit")?,
            precision: column(row, "precision")?,
            display_precision: column(row, "display_precision")?,
            class: class(&column::<String>(row, "class")?)?,
            valuation_policy: valuation(row)?,
            issuer: issuer(row)?,
            reference: None,
            aliases: Vec::new(),
        },
        revision: Revision(column(row, "revision")?),
    })
}

#[doc = r" Inserts or replaces the live asset row of `record` and replaces its reference rows."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns invalid input for an invalid record, and adapter errors, including a reference"]
#[doc = r" another asset already holds."]
pub(crate) fn write_asset(tx: &Transaction<'_>, record: &AssetRecord) -> Result<(), StorageError> {
    record.validate()?;
    let definition = &record.definition;
    let (valuation, valuation_asset, valuation_value) =
        valuation_columns(&definition.valuation_policy);
    tx.execute(
        "INSERT INTO catalogue_assets(id,code,label,unit,precision,display_precision,class,valuation,valuation_asset,valuation_value,issuer_code,issuer_name,revision) \
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13) ON CONFLICT(id) DO UPDATE SET \
         code=excluded.code,label=excluded.label,unit=excluded.unit,precision=excluded.precision,\
         display_precision=excluded.display_precision,class=excluded.class,valuation=excluded.valuation,\
         valuation_asset=excluded.valuation_asset,valuation_value=excluded.valuation_value,\
         issuer_code=excluded.issuer_code,issuer_name=excluded.issuer_name,revision=excluded.revision,deleted_revision=NULL",
        params![
            asset_blob(definition.id),
            definition.code,
            definition.label,
            definition.unit.as_str(),
            definition.precision,
            definition.display_precision,
            definition.class.as_str(),
            valuation,
            valuation_asset,
            valuation_value,
            definition.issuer.as_ref().map(|issuer| issuer.code.as_str()),
            definition.issuer.as_ref().map(|issuer| issuer.name.as_str()),
            record.revision.0
        ],
    )
    .map_err(|e| map_sql_error("writing asset", e))?;
    references::replace(tx, definition)
}

#[doc = r" Reads the live asset holding `reference` as its primary reference or an alias."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns adapter and corruption errors from the read."]
pub(crate) fn asset_by_reference(
    db: &Connection,
    reference: &AssetReference,
) -> Result<Option<AssetRecord>, StorageError> {
    let (kind, network, identity) = reference_columns(reference);
    ASSETS.read_one(
        db,
        "deleted_revision IS NULL AND id=(SELECT asset_id FROM catalogue_asset_references WHERE kind=?1 AND network IS ?2 AND identity=?3)",
        params![kind, network, identity],
    )
}
