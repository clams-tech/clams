#![doc = r" Typed rows of managed-balance activities and their legs: writing, removal and parsing back into validated activities."]

use clams_journal::transfer::managed_balance::{
    BalanceEffect, ManagedAccountKind, ManagedBalanceActivity, ManagedBalanceActivityInput,
    ManagedBalanceLeg, ManagedLegTarget,
};
use clams_ledger::{Amount, AssetId, ConnectionId, EntrySide, Uuid};
use rusqlite::{Connection, Row, Transaction, params};
use rust_decimal::Decimal;

use super::keyed_page::{KeyedRows, read_keyed_one, read_keyed_page};
use crate::api::StorageError;
use crate::codec::{asset_blob, connection_blob, decode_datetime, decode_i128, map_sql_error};

const ACTIVITY_SELECT: &str =
    "SELECT provider_id, occurred_at, asset_id, precision, description FROM managed_activities";

const LEG_SELECT: &str = "SELECT leg_id, target, account_key, category, link_key, source_kind, increases_on, effect, \
     amount_mantissa, instrument_ref FROM managed_activity_legs WHERE connection_id = ?1 AND provider_id = ?2 ORDER BY leg_id";

fn read_error(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading managed activities", error)
}

fn write_error(error: rusqlite::Error) -> StorageError {
    map_sql_error("writing managed activities", error)
}

fn corrupt(provider_id: &str, what: impl std::fmt::Display) -> StorageError {
    StorageError::Corruption(format!(
        "stored managed activity {provider_id} is invalid: {what}"
    ))
}

#[doc = "The activity's stored facts before its legs are read."]
struct Head {
    provider_id: String,
    occurred_at: i64,
    asset: Vec<u8>,
    precision: i64,
    description: Option<String>,
}

fn head(row: &Row<'_>) -> Result<Head, StorageError> {
    let provider_id: Vec<u8> = row.get(0).map_err(read_error)?;
    let provider_id = String::from_utf8(provider_id).map_err(StorageError::corrupt_because(
        "stored managed activity provider id is not UTF-8",
    ))?;
    Ok(Head {
        provider_id,
        occurred_at: row.get(1).map_err(read_error)?,
        asset: row.get(2).map_err(read_error)?,
        precision: row.get(3).map_err(read_error)?,
        description: row.get(4).map_err(read_error)?,
    })
}

#[doc = "Stores `activity` under its connection and source event id unless the stored activity already equals it,"]
#[doc = "and returns how many activities changed."]
pub(super) fn replace_activity(
    transaction: &Transaction<'_>,
    activity: &ManagedBalanceActivity,
) -> Result<usize, StorageError> {
    let connection_id = activity.connection();
    let provider_id = activity.source_event_id();
    if read_activity(transaction, connection_id, provider_id)?.as_ref() == Some(activity) {
        return Ok(0);
    }
    let precision = activity
        .legs()
        .first()
        .map(|leg| leg.amount.precision())
        .ok_or_else(|| StorageError::InvalidInput("a managed activity has no legs".to_owned()))?;
    delete_activity(transaction, connection_id, provider_id).map(drop)?;
    let connection = connection_blob(connection_id);
    transaction
        .prepare_cached(
            "INSERT INTO managed_activities(connection_id, provider_id, occurred_at, asset_id, precision, description, revision) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1))",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection,
                provider_id.as_bytes(),
                activity.occurred_at().timestamp(),
                asset_blob(activity.asset()),
                precision,
                activity.facts().description
            ])
        })
        .map_err(write_error)?;
    for leg in activity.legs() {
        write_leg(transaction, (connection, provider_id), leg)?;
    }
    Ok(1)
}

#[doc = "The typed target columns of one leg: kind code, account key, category, link key, source kind and increase side."]
type TargetColumns<'a> = (
    i64,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a str>,
    Option<i64>,
);

fn target_columns(target: &ManagedLegTarget) -> TargetColumns<'_> {
    match target {
        ManagedLegTarget::ManagedAccount { provider_key, kind } => {
            let code = match kind {
                ManagedAccountKind::Deposit => 0,
                ManagedAccountKind::Credit => 1,
            };
            (code, Some(provider_key), None, None, None, None)
        }
        ManagedLegTarget::Income { category } => (2, None, category.as_deref(), None, None, None),
        ManagedLegTarget::Expense { category } => (3, None, category.as_deref(), None, None, None),
        ManagedLegTarget::Fee { category } => (4, None, category.as_deref(), None, None, None),
        ManagedLegTarget::TransferClearing { link_key } => {
            (5, None, None, Some(link_key), None, None)
        }
        ManagedLegTarget::Unclassified {
            source_kind,
            increases_on,
        } => (
            6,
            None,
            None,
            None,
            source_kind.as_deref(),
            Some(side_code(*increases_on)),
        ),
    }
}

const fn side_code(side: EntrySide) -> i64 {
    match side {
        EntrySide::Debit => 0,
        EntrySide::Credit => 1,
    }
}

fn write_leg(
    transaction: &Transaction<'_>,
    (connection, provider_id): ([u8; 16], &str),
    leg: &ManagedBalanceLeg,
) -> Result<(), StorageError> {
    let (target, account_key, category, link_key, source_kind, increases_on) =
        target_columns(&leg.target);
    let effect = match leg.effect {
        BalanceEffect::Increase => 0_i64,
        BalanceEffect::Decrease => 1_i64,
    };
    transaction
        .prepare_cached(
            "INSERT INTO managed_activity_legs(connection_id, provider_id, leg_id, target, account_key, category, link_key, \
             source_kind, increases_on, effect, amount_mantissa, instrument_ref) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection,
                provider_id.as_bytes(),
                leg.id,
                target,
                account_key,
                category,
                link_key,
                source_kind,
                increases_on,
                effect,
                leg.amount.value().mantissa().to_be_bytes(),
                leg.instrument_ref
            ])
        })
        .map(drop)
        .map_err(write_error)
}

#[doc = "Removes the stored activity and its legs, keeping the plugin record, and returns how many activities it removed."]
pub(super) fn delete_activity(
    transaction: &Transaction<'_>,
    connection_id: ConnectionId,
    provider_id: &str,
) -> Result<usize, StorageError> {
    transaction
        .prepare_cached(
            "DELETE FROM managed_activities WHERE connection_id = ?1 AND provider_id = ?2",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection_blob(connection_id),
                provider_id.as_bytes()
            ])
        })
        .map_err(write_error)
}

#[doc = "Reads the stored activity of one source event, parsed into a validated activity."]
pub(super) fn read_activity(
    connection: &Connection,
    connection_id: ConnectionId,
    provider_id: &str,
) -> Result<Option<ManagedBalanceActivity>, StorageError> {
    read_keyed_one(
        connection,
        ACTIVITY_SELECT,
        (connection_id, provider_id.as_bytes()),
        head,
    )?
    .map(|head| activity(connection, connection_id, head))
    .transpose()
}

#[doc = "Reads up to `limit` stored activities in provider-id order after `after`, each parsed into a validated activity."]
pub(super) fn read_activities(
    connection: &Connection,
    (connection_id, after, limit): (ConnectionId, Option<&str>, usize),
    maximum: usize,
) -> Result<Vec<ManagedBalanceActivity>, StorageError> {
    read_keyed_page(
        connection,
        (ACTIVITY_SELECT, KeyedRows::All),
        (connection_id, after.map(str::as_bytes), limit),
        maximum,
        head,
    )?
    .into_iter()
    .map(|head| activity(connection, connection_id, head))
    .collect()
}

fn activity(
    connection: &Connection,
    connection_id: ConnectionId,
    head: Head,
) -> Result<ManagedBalanceActivity, StorageError> {
    let id = head.provider_id.as_str();
    let precision = u8::try_from(head.precision).map_err(|error| corrupt(id, error))?;
    let mut statement = connection.prepare_cached(LEG_SELECT).map_err(read_error)?;
    let mut rows = statement
        .query(params![connection_blob(connection_id), id.as_bytes()])
        .map_err(read_error)?;
    let mut legs = Vec::new();
    while let Some(row) = rows.next().map_err(read_error)? {
        legs.push(leg(row, id, precision)?);
    }
    let asset = Uuid::from_slice(&head.asset)
        .map_err(|error| corrupt(id, error))
        .and_then(|uuid| AssetId::try_from(uuid).map_err(|error| corrupt(id, error)))?;
    let occurred_at = decode_datetime(head.occurred_at, 0, "managed activity")?;
    let facts = ManagedBalanceActivityInput {
        connection: connection_id,
        source_event_id: head.provider_id.clone(),
        occurred_at,
        asset,
        description: head.description,
        legs,
    };
    ManagedBalanceActivity::try_new(facts, precision).map_err(|error| corrupt(id, error))
}

fn leg(row: &Row<'_>, id: &str, precision: u8) -> Result<ManagedBalanceLeg, StorageError> {
    let effect = match row.get::<_, i64>(7).map_err(read_error)? {
        0 => BalanceEffect::Increase,
        1 => BalanceEffect::Decrease,
        code => return Err(corrupt(id, format!("leg effect {code} is unknown"))),
    };
    let mantissa = decode_i128(
        &row.get::<_, Vec<u8>>(8).map_err(read_error)?,
        "managed leg amount",
    )?;
    let amount = Decimal::try_from_i128_with_scale(mantissa, u32::from(precision))
        .map_err(|error| corrupt(id, error))
        .and_then(|value| Amount::new(value, precision).map_err(|error| corrupt(id, error)))?;
    Ok(ManagedBalanceLeg {
        id: row.get(0).map_err(read_error)?,
        target: target(row, id)?,
        effect,
        amount,
        instrument_ref: row.get(9).map_err(read_error)?,
    })
}

fn target(row: &Row<'_>, id: &str) -> Result<ManagedLegTarget, StorageError> {
    let text = |index| row.get::<_, Option<String>>(index).map_err(read_error);
    let missing = |what: &str| corrupt(id, format!("a leg is missing its {what}"));
    let (code, account_key, category, link_key, source_kind) = (
        row.get::<_, i64>(1).map_err(read_error)?,
        text(2)?,
        text(3)?,
        text(4)?,
        text(5)?,
    );
    let account = |kind| {
        account_key
            .clone()
            .map(|provider_key| ManagedLegTarget::ManagedAccount { provider_key, kind })
            .ok_or_else(|| missing("account key"))
    };
    match code {
        0 => account(ManagedAccountKind::Deposit),
        1 => account(ManagedAccountKind::Credit),
        2 => Ok(ManagedLegTarget::Income { category }),
        3 => Ok(ManagedLegTarget::Expense { category }),
        4 => Ok(ManagedLegTarget::Fee { category }),
        5 => link_key
            .map(|link_key| ManagedLegTarget::TransferClearing { link_key })
            .ok_or_else(|| missing("link key")),
        6 => {
            let increases_on = match row.get::<_, Option<i64>>(6).map_err(read_error)? {
                Some(0) => EntrySide::Debit,
                Some(1) => EntrySide::Credit,
                Some(_) | None => return Err(missing("increase side")),
            };
            Ok(ManagedLegTarget::Unclassified {
                source_kind,
                increases_on,
            })
        }
        _ => Err(corrupt(id, format!("leg target {code} is unknown"))),
    }
}
