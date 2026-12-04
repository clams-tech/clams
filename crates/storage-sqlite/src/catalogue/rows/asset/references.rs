#![doc = r" An asset's primary reference and aliases as typed `catalogue_asset_references` rows."]

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, Row, Transaction, params, params_from_iter};

use super::super::{column, unknown_token, uuid_id};
use crate::api::StorageError;
use crate::api::catalogue::{AssetDefinition, AssetRecord, AssetReference};
use crate::codec::{asset_blob, map_sql_error};

#[doc = r" The kind token, scoping network (absent for fiat) and identity of one reference."]
pub(crate) fn reference_columns(reference: &AssetReference) -> (&'static str, Option<&str>, &str) {
    match reference {
        AssetReference::Fiat { code } => ("fiat", None, code),
        AssetReference::Native { network, symbol } => ("native", Some(network), symbol),
        AssetReference::Token { network, identity } => ("token", Some(network), identity),
    }
}

fn reference(row: &Row<'_>) -> Result<AssetReference, StorageError> {
    let kind: String = column(row, "kind")?;
    let network: Option<String> = column(row, "network")?;
    let identity: String = column(row, "identity")?;
    Ok(match (kind.as_str(), network) {
        ("fiat", None) => AssetReference::Fiat { code: identity },
        ("native", Some(network)) => AssetReference::Native {
            network,
            symbol: identity,
        },
        ("token", Some(network)) => AssetReference::Token { network, identity },
        ("fiat", Some(_)) | ("native" | "token", None) => {
            return Err(StorageError::Corruption(format!(
                "asset reference of kind {kind} has a network only native and token references keep"
            )));
        }
        (other, _) => return Err(unknown_token("asset reference kind", other)),
    })
}

#[doc = r" The primary reference and aliases one asset owns."]
#[derive(Clone, Default)]
struct Owned {
    primary: Option<AssetReference>,
    aliases: Vec<AssetReference>,
}

#[doc = r" Reads the references of every asset in `records` with one query and sets them, aliases in order."]
pub(super) fn attach(
    db: &Connection,
    records: &mut [&mut AssetRecord],
) -> Result<(), StorageError> {
    let owners = records
        .iter()
        .map(|record| asset_blob(record.definition.id))
        .collect::<BTreeSet<_>>();
    let placeholders = vec!["(?)"; owners.len()].join(",");
    let mut statement = db
        .prepare(&format!(
            "WITH owners(id) AS (VALUES {placeholders}) SELECT r.asset_id,r.is_primary,r.kind,r.network,r.identity \
             FROM catalogue_asset_references r JOIN owners ON r.asset_id=owners.id"
        ))
        .map_err(|e| map_sql_error("preparing asset references", e))?;
    let mut rows = statement
        .query(params_from_iter(owners))
        .map_err(|e| map_sql_error("querying asset references", e))?;
    let mut owned = BTreeMap::<clams_ledger::AssetId, Owned>::new();
    while let Some(row) = rows
        .next()
        .map_err(|e| map_sql_error("reading asset references", e))?
    {
        let asset = uuid_id(row, "asset_id", "asset reference")?;
        let value = reference(row)?;
        let entry = owned.entry(asset).or_default();
        if !column::<bool>(row, "is_primary")? {
            entry.aliases.push(value);
        } else if entry.primary.replace(value).is_some() {
            return Err(StorageError::Corruption(
                "an asset has more than one primary reference".to_owned(),
            ));
        }
    }
    for record in records {
        let found = owned
            .get(&record.definition.id)
            .cloned()
            .unwrap_or_default();
        let mut aliases = found.aliases;
        aliases.sort();
        record.definition.reference = found.primary;
        record.definition.aliases = aliases;
    }
    Ok(())
}

#[doc = r" Replaces the reference rows of `definition` with its primary reference and aliases."]
pub(super) fn replace(
    tx: &Transaction<'_>,
    definition: &AssetDefinition,
) -> Result<(), StorageError> {
    let id = asset_blob(definition.id);
    tx.execute(
        "DELETE FROM catalogue_asset_references WHERE asset_id=?1",
        params![id],
    )
    .map_err(|e| map_sql_error("replacing asset aliases", e))?;
    let primary = definition.reference.iter().map(|value| (true, value));
    let aliases = definition.aliases.iter().map(|value| (false, value));
    for (is_primary, value) in primary.chain(aliases) {
        let (kind, network, identity) = reference_columns(value);
        tx.execute(
            "INSERT INTO catalogue_asset_references(asset_id,is_primary,kind,network,identity) VALUES(?1,?2,?3,?4,?5)",
            params![id, is_primary, kind, network, identity],
        )
        .map_err(|e| map_sql_error("writing unique asset reference", e))?;
    }
    Ok(())
}
