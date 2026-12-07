#![doc = r" The SQLite schema: creation of a new root and validation of an existing one."]

use crate::api::{EngineKind, ROOT_FORMAT_VERSION, RootId, RootInfo, StorageError};
use rusqlite::{Connection, TransactionBehavior, params};

use crate::codec::{asset_blob, map_sql_error, root_id_blob};

const SCHEMA: &str = concat!(
    include_str!("root_state_schema.sql"),
    include_str!("connection_schema.sql"),
    include_str!("root_schema.sql"),
    include_str!("journals_schema.sql"),
    include_str!("journals_indexes.sql"),
    include_str!("catalogue_schema.sql"),
    include_str!("statement_schema.sql"),
    include_str!("rates/schema.sql"),
    include_str!("archive_schema.sql")
);

#[doc = r" SQLite header `application_id` (`0x434C4D53`, ASCII `CLMS`) identifying a Clams root database."]
pub(crate) const SQLITE_APPLICATION_ID: i32 = 1_129_074_003;

#[doc = r" The single root schema implemented by this adapter."]
pub(crate) const SQLITE_SCHEMA_VERSION: u32 = 1;

pub(crate) fn create(connection: &mut Connection, root_id: RootId) -> Result<(), StorageError> {
    create_with_info(
        connection,
        &RootInfo {
            reporting_currency: None,
            root_id,
            engine: EngineKind::Sqlite,
            format_version: ROOT_FORMAT_VERSION,
            instance_epoch: clams_ledger::Generation(1),
            data_revision: clams_ledger::Revision(0),
            journal_metadata_revision: clams_ledger::Revision(0),
            chart_revision: clams_ledger::Revision(0),
        },
        &[],
        &[],
    )
}

pub(crate) fn create_with_info(
    connection: &mut Connection,
    root: &RootInfo,
    assets: &[crate::api::catalogue::AssetDefinition],
    accounts: &[crate::api::catalogue::AccountDefinition],
) -> Result<(), StorageError> {
    if root.format_version != ROOT_FORMAT_VERSION {
        return Err(StorageError::UnsupportedFormat {
            component: "root",
            version: root.format_version,
        });
    }
    if let Some(id) = root.reporting_currency
        && !assets
            .iter()
            .any(|definition| definition.id == id && definition.is_reporting_fiat())
    {
        return Err(StorageError::InvalidInput("initial reporting currency must name a supplied native-fiat asset in currency units at precision 2".to_owned()));
    }
    connection
        .pragma_update(None, "auto_vacuum", "INCREMENTAL")
        .map_err(|error| map_sql_error("enabling incremental auto_vacuum", error))?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| map_sql_error("starting root creation", error))?;
    let table_count: u64 = transaction
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = 'root_state'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| map_sql_error("inspecting root creation", error))?;
    if table_count != 0 {
        return Err(StorageError::InvalidInput(
            "SQLite root database is already initialized".to_owned(),
        ));
    }
    transaction
        .execute_batch(SCHEMA)
        .map_err(|error| map_sql_error("creating SQLite schema", error))?;
    for definition in assets {
        crate::catalogue::write_asset(
            &transaction,
            &crate::api::catalogue::AssetRecord {
                definition: definition.clone(),
                revision: clams_ledger::Revision(1),
            },
        )?;
    }
    transaction
        .execute(
            "INSERT INTO root_state(singleton, root_id, format_version, instance_epoch, data_revision, journal_metadata_revision, chart_revision, reporting_currency) VALUES(1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                root_id_blob(root.root_id),
                root.format_version,
                root.instance_epoch.0,
                root.data_revision.0,
                root.journal_metadata_revision.0,
                root.chart_revision.0,
                root.reporting_currency.map(asset_blob)
            ],
        )
        .map_err(|error| map_sql_error("initializing root state", error))?;
    crate::catalogue::initialize_accounts(&transaction, accounts)?;
    transaction
        .commit()
        .map_err(|error| map_sql_error("committing root creation", error))
}

#[doc = r" Checks the current schema without altering an existing database."]
pub(crate) fn validate(connection: &Connection) -> Result<(), StorageError> {
    let app_id = application_id(connection)?;
    if app_id != SQLITE_APPLICATION_ID {
        return Err(StorageError::Corruption(format!(
            "unsupported SQLite application_id {app_id}; expected {SQLITE_APPLICATION_ID}"
        )));
    }
    let version = schema_version(connection)?;
    if version != SQLITE_SCHEMA_VERSION {
        return Err(unsupported_schema(version));
    }
    validate_foreign_keys(connection)?;
    validate_layout(connection)?;
    crate::read_root(connection).map(|_| ())
}

fn validate_layout(connection: &Connection) -> Result<(), StorageError> {
    connection
        .prepare(
            "SELECT l.id,l.from_journal,l.from_line,l.to_journal,l.to_line,l.asserted_seconds,l.asserted_nanos,c.connection_id,c.generation,c.configuration_revision,c.source_id,c.source_revision,\
             cs.kind,cs.value,st.key,st.version,st.value_json,st.revision,n.instrument_key,n.label,j.canonical_entity_id,j.unit_key,\
             k.plugin_id,p.mapping_version,p.trade_settled_at,p.trade_settled_nanos,p.trade_sold_asset,p.trade_sold_amount,p.trade_sold_precision,\
             p.trade_bought_asset,p.trade_bought_amount,p.trade_bought_precision,p.transfer_settled_at,p.transfer_direction,p.transfer_asset,p.transfer_principal_mantissa,p.transfer_principal_precision,p.transfer_network,p.transfer_txid,p.transfer_payment_hash,\
             ptc.charge_id,ptc.kind,ptc.asset,ptc.amount,ptc.precision,v.precision,g.account_key,g.increases_on,\
             d.quantity_mantissa,d.quantity_precision,d.designated_seconds,d.designated_nanos,\
             x.effective_seconds,x.effective_nanos,x.custody_id,x.position,x.acquisition_lot_id,x.quantity_mantissa,x.quantity_precision,\
             o.tls_mode,o.tls_certificate,o.deleted_revision,ca.deleted_revision,cas.deleted_revision,cc.deleted_revision,\
             ct.statement_hash,ct.statement_time,cp.wallet_opened,lcm.block_hash,lc.remote_node,\
             px.amount_msat,px.fees_msat,px.created_at_ms,px.completed_at_ms,era.etag,sf.imported_at_ms,\
             m.rate_mantissa,m.rate_precision,m.rate_pair,m.custody_asset_account,m.custody_liability_account,m.custody_fee_payer,\
             pdt.day_utc,pdt.amount_mantissa \
             FROM transfer_links l CROSS JOIN connection_material c CROSS JOIN connection_material_secrets cs CROSS JOIN settings st \
             CROSS JOIN event_metadata m CROSS JOIN event_metadata_tags t CROSS JOIN journal_account_adjustments a CROSS JOIN journals j CROSS JOIN issues i CROSS JOIN root_state r CROSS JOIN instruments n \
             CROSS JOIN connections k CROSS JOIN plugin_records p CROSS JOIN plugin_trade_charges ptc CROSS JOIN managed_activities v CROSS JOIN managed_activity_legs g \
             CROSS JOIN lot_designations d CROSS JOIN cutover_allocations x CROSS JOIN catalogue_onchain_sources o CROSS JOIN catalogue_accounts ca CROSS JOIN catalogue_assets cas CROSS JOIN catalogue_connection_configurations cc \
             CROSS JOIN connection_transactions ct CROSS JOIN chain_prevouts cp CROSS JOIN ln_chain_moves lcm CROSS JOIN ln_channels lc CROSS JOIN phoenixd_payments px CROSS JOIN exchange_rate_archives era CROSS JOIN statement_files sf \
             CROSS JOIN posting_daily_totals pdt \
             WHERE m.event_id=t.event_id AND a.event_id=m.event_id AND a.journal_id IS NOT NULL AND i.event_id IS NOT NULL AND r.reporting_currency IS NOT NULL LIMIT 0",
        )
        .map(drop)
        .map_err(|source| {
            StorageError::backend(
                "unsupported SQLite v1 layout; create a new development root",
                source,
            )
        })
}

fn application_id(connection: &Connection) -> Result<i32, StorageError> {
    connection
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(|error| map_sql_error("checking SQLite application_id", error))
}

fn schema_version(connection: &Connection) -> Result<u32, StorageError> {
    connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|error| map_sql_error("checking SQLite schema version", error))
}

fn validate_foreign_keys(connection: &Connection) -> Result<(), StorageError> {
    let foreign_keys: bool = connection
        .pragma_query_value(None, "foreign_keys", |row| row.get(0))
        .map_err(|error| map_sql_error("checking foreign keys", error))?;
    if !foreign_keys {
        return Err(StorageError::Corruption(
            "SQLite foreign-key enforcement is disabled".to_owned(),
        ));
    }
    Ok(())
}

const fn unsupported_schema(version: u32) -> StorageError {
    StorageError::UnsupportedFormat {
        component: "SQLite schema",
        version,
    }
}
