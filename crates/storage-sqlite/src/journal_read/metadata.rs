#![doc = r" Report metadata for the accounts, assets and connections a generation references."]

use std::collections::{BTreeMap, BTreeSet};

pub(super) mod connections;

use crate::journal_members::POSTED_CONNECTIONS;

use super::{
    AccountId, AccountRecord, AssetId, AssetRecord, ConnectionConfigurationRecord, ConnectionId,
    JournalAccountMetadata, JournalAssetMetadata, JournalConnectionMetadata, JournalReportMetadata,
    SqliteJournalRead, StorageError, decode_account_id, decode_asset_id, decode_connection_id,
    enforce_metadata_id_bound, load_connection_catalogue_records, load_text_catalogue_records,
    map_sql_error,
};

struct IdScan {
    sql: String,
    prepare: &'static str,
    query: &'static str,
    read: &'static str,
}

impl SqliteJournalRead<'_> {
    #[doc = r" Constructs complete report metadata for exactly the IDs referenced by this generation."]
    #[doc = r""]
    #[doc = r" Effective account adjustments are included. Deleted catalogue entries resolve through"]
    #[doc = r" retained deleted rows, and account definitions include only the required parent ancestry."]
    #[doc = r" Missing metadata is never replaced with fabricated display values."]
    #[doc = r" Every record is loaded from the root snapshot bound to this journal read."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if referenced catalogue identities are missing or invalid, metadata"]
    #[doc = r" exceeds the configured bounds, account ancestry is cyclic, or SQLite reads fail."]
    pub fn report_metadata(&self) -> Result<JournalReportMetadata, StorageError> {
        let maximum = self.limits.max_rows;
        let (direct_account_count, asset_count, connection_count) =
            self.referenced_metadata_counts()?;
        let non_account_count = asset_count.saturating_add(connection_count);
        if non_account_count > maximum {
            return Err(metadata_rows_limit(maximum, non_account_count));
        }
        let account_allowance = maximum.saturating_sub(non_account_count);
        if direct_account_count > account_allowance {
            return Err(metadata_rows_limit(
                maximum,
                direct_account_count.saturating_add(non_account_count),
            ));
        }

        let direct_accounts = self.referenced_accounts(account_allowance)?;
        let asset_ids = self.referenced_assets(asset_count)?;
        let connection_ids = self.referenced_connections(connection_count)?;
        let account_records = self.referenced_account_records(
            &direct_accounts,
            account_allowance,
            non_account_count,
            maximum,
        )?;
        let asset_records = load_text_catalogue_records(
            &self.view.connection,
            &crate::catalogue::rows::ASSETS,
            &asset_ids
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            "asset",
        )?;
        let connection_records =
            load_connection_catalogue_records(&self.view.connection, &connection_ids)?;

        validate_report_catalogue_records(&account_records, &asset_records, &connection_records)?;

        Ok(JournalReportMetadata {
            accounts: direct_accounts
                .iter()
                .map(|id| {
                    let record = account_records.get(id).ok_or_else(|| {
                        StorageError::Corruption(format!(
                            "journal generation references account {id} without metadata"
                        ))
                    })?;
                    Ok(JournalAccountMetadata {
                        id: *id,
                        label: record.definition.label.clone(),
                        kind: record.definition.kind,
                    })
                })
                .collect::<Result<Vec<_>, StorageError>>()?,
            account_definitions: account_records
                .into_values()
                .map(|record| record.definition)
                .collect(),
            assets: asset_ids
                .into_iter()
                .zip(asset_records)
                .map(|(id, record)| {
                    let unit = record.definition.report_unit().to_owned();
                    JournalAssetMetadata {
                        id,
                        code: record.definition.code,
                        unit,
                        precision: record.definition.precision,
                    }
                })
                .collect(),
            connections: connections::rows(
                &self.view.connection,
                connection_ids,
                connection_records,
            )?,
            instrument_labels: self.instrument_labels()?,
        })
    }

    fn referenced_count(&self, sql: &str, operation: &'static str) -> Result<u64, StorageError> {
        self.view
            .connection
            .query_row(
                &format!(
                    "WITH RECURSIVE {}, {sql}",
                    crate::read::transfer_links::adjustments_cte(
                        self.view.transfer_links()?,
                        self.view.custody_overlays()?
                    )
                ),
                [],
                |row| row.get::<_, u64>(0),
            )
            .map_err(|error| map_sql_error(operation, error))
    }

    fn referenced_metadata_counts(&self) -> Result<(u64, u64, u64), StorageError> {
        let account_count = self.referenced_count(
            &format!(
                "{} SELECT COUNT(*) FROM ({})",
                distinct_ids("account_id"),
                ACCOUNT_UNION
            ),
            "counting generation account metadata IDs",
        )?;
        let asset_count = self.referenced_count(
            &format!(
                "{} SELECT COUNT(*) FROM ids WHERE id IS NOT NULL",
                distinct_ids("asset_id")
            ),
            "counting generation asset metadata IDs",
        )?;
        let connection_count = self.referenced_count(
            &format!("{POSTED_CONNECTIONS} SELECT COUNT(*) FROM ids"),
            "counting generation connection metadata IDs",
        )?;
        Ok((account_count, asset_count, connection_count))
    }

    fn referenced_ids<T>(
        &self,
        scan: &IdScan,
        maximum: u64,
        decode: fn(&[u8]) -> Result<T, StorageError>,
    ) -> Result<Vec<T>, StorageError> {
        let mut statement = self
            .view
            .connection
            .prepare(&format!(
                "WITH RECURSIVE {}, {}",
                crate::read::transfer_links::adjustments_cte(
                    self.view.transfer_links()?,
                    self.view.custody_overlays()?
                ),
                scan.sql
            ))
            .map_err(|error| map_sql_error(scan.prepare, error))?;
        let ids = statement
            .query_map(
                [i64::try_from(maximum.saturating_add(1)).unwrap_or(i64::MAX)],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .map_err(|error| map_sql_error(scan.query, error))?
            .map(|row| decode(&row.map_err(|error| map_sql_error(scan.read, error))?))
            .collect::<Result<Vec<_>, _>>()?;
        enforce_metadata_id_bound(ids, maximum, "journal report metadata rows")
    }

    fn referenced_accounts(&self, maximum: u64) -> Result<Vec<AccountId>, StorageError> {
        self.referenced_ids(
            &IdScan {
                sql: format!(
                    "{} {} ORDER BY 1 LIMIT ?1",
                    distinct_ids("account_id"),
                    ACCOUNT_UNION
                ),
                prepare: "preparing generation account metadata IDs",
                query: "querying generation account metadata IDs",
                read: "reading generation account metadata ID",
            },
            maximum,
            decode_account_id,
        )
    }

    fn referenced_assets(&self, maximum: u64) -> Result<Vec<AssetId>, StorageError> {
        self.referenced_ids(
            &IdScan {
                sql: format!(
                    "{} SELECT id FROM ids WHERE id IS NOT NULL ORDER BY id LIMIT ?1",
                    distinct_ids("asset_id")
                ),
                prepare: "preparing generation asset metadata IDs",
                query: "querying generation asset metadata IDs",
                read: "reading generation asset metadata ID",
            },
            maximum,
            decode_asset_id,
        )
    }

    fn referenced_connections(&self, maximum: u64) -> Result<Vec<ConnectionId>, StorageError> {
        self.referenced_ids(
            &IdScan {
                sql: format!("{POSTED_CONNECTIONS} SELECT id FROM ids ORDER BY id LIMIT ?1"),
                prepare: "preparing generation connection metadata IDs",
                query: "querying generation connection metadata IDs",
                read: "reading generation connection metadata ID",
            },
            maximum,
            decode_connection_id,
        )
    }

    fn referenced_account_records(
        &self,
        direct: &[AccountId],
        maximum_accounts: u64,
        other_rows: u64,
        maximum_rows: u64,
    ) -> Result<BTreeMap<AccountId, AccountRecord>, StorageError> {
        let mut records = BTreeMap::new();
        let mut scheduled = direct.iter().copied().collect::<BTreeSet<_>>();
        let mut pending = direct.to_vec();
        while !pending.is_empty() {
            let requested = pending.iter().map(ToString::to_string).collect::<Vec<_>>();
            let loaded = load_text_catalogue_records(
                &self.view.connection,
                &crate::catalogue::rows::ACCOUNTS,
                &requested,
                "account",
            )?;
            let mut next = BTreeSet::new();
            for (id, record) in pending.into_iter().zip(loaded) {
                if let Some(parent) = record.definition.parent_id
                    && !scheduled.contains(&parent)
                {
                    let current_accounts = u64::try_from(scheduled.len()).unwrap_or(u64::MAX);
                    if current_accounts >= maximum_accounts {
                        return Err(metadata_rows_limit(
                            maximum_rows,
                            current_accounts
                                .saturating_add(1)
                                .saturating_add(other_rows),
                        ));
                    }
                    scheduled.insert(parent);
                    next.insert(parent);
                }
                records.insert(id, record);
            }
            pending = next.into_iter().collect();
        }
        validate_account_ancestry(&records)?;
        Ok(records)
    }
}

fn validate_report_catalogue_records(
    accounts: &BTreeMap<AccountId, AccountRecord>,
    assets: &[AssetRecord],
    connections: &[(ConnectionConfigurationRecord, bool)],
) -> Result<(), StorageError> {
    for record in accounts.values() {
        record.validate().map_err(|error| {
            StorageError::Corruption(format!(
                "invalid durable journal catalogue metadata: {error}"
            ))
        })?;
    }
    for record in assets {
        record.validate().map_err(|error| {
            StorageError::Corruption(format!(
                "invalid durable journal catalogue metadata: {error}"
            ))
        })?;
    }
    for (record, _) in connections {
        record.validate().map_err(|error| {
            StorageError::Corruption(format!(
                "invalid durable journal catalogue metadata: {error}"
            ))
        })?;
    }
    Ok(())
}

#[doc = r" A recursive query naming each distinct value of a `postings` column once, by one index seek"]
#[doc = r" per value, so it costs the number of distinct values rather than the number of postings."]
fn distinct_ids(column: &str) -> String {
    format!(
        "ids(id) AS (SELECT MIN({column}) FROM postings UNION ALL SELECT (SELECT MIN({column}) FROM postings WHERE {column}>ids.id) FROM ids WHERE ids.id IS NOT NULL)"
    )
}

#[doc = r" The accounts the postings name plus the accounts live overrides name, as one compound select"]
#[doc = r" over the recursive `ids` of [`distinct_ids`]."]
const ACCOUNT_UNION: &str = "SELECT id FROM ids WHERE id IS NOT NULL UNION SELECT DISTINCT a.account_id FROM effective_adjustments a JOIN journals j ON j.journal_id=a.journal_id AND j.canonical_entity_id=a.event_id";

const fn metadata_rows_limit(maximum: u64, actual: u64) -> StorageError {
    StorageError::LimitExceeded {
        resource: "journal report metadata rows",
        maximum,
        actual,
    }
}

fn validate_account_ancestry(
    records: &BTreeMap<AccountId, AccountRecord>,
) -> Result<(), StorageError> {
    let mut complete = BTreeSet::new();
    for start in records.keys().copied() {
        let mut path = Vec::new();
        let mut positions = BTreeSet::new();
        let mut cursor = Some(start);
        while let Some(id) = cursor {
            if complete.contains(&id) {
                break;
            }
            if !positions.insert(id) {
                return Err(StorageError::Corruption(
                    "journal report account ancestry contains a cycle".to_owned(),
                ));
            }
            let record = records.get(&id).ok_or_else(|| {
                StorageError::Corruption(format!(
                    "journal report account ancestry references missing account {id}"
                ))
            })?;
            path.push(id);
            cursor = record.definition.parent_id;
        }
        complete.extend(path);
    }
    Ok(())
}
