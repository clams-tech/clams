#![doc = r" Paged catalogue reads of accounts, assets and on-chain sources."]

use super::rows::{ACCOUNTS, ASSETS, ONCHAIN_SOURCES, RecordTable, asset_by_reference};
use super::{
    AccountCursor, AccountId, AccountRecord, AssetCursor, AssetId, AssetRecord, AssetReference,
    ConnectionConfigurationRecord, ConnectionId, LightningNodeSourceNamespace, NwcSourceNamespace,
    OnchainSourceCursor, OnchainSourceId, OnchainSourceRecord, Page, PageLimit, SqliteReadView,
    StorageError, WatchedSources, account, asset, batch_json_connections, batch_records,
    configuration, invalid, onchain_source,
};
use rusqlite::params;

#[doc = r" One keyset-paged listing: its table and the filter that resumes, orders and limits it."]
struct PageSpec<T: 'static> {
    table: &'static RecordTable<T>,
    filter: &'static str,
}

const ACCOUNT_PAGE: PageSpec<AccountRecord> = PageSpec {
    table: &ACCOUNTS,
    filter: "deleted_revision IS NULL AND (sort_order,id)>(?1,?2) ORDER BY sort_order,id LIMIT ?3",
};

const ASSET_PAGE: PageSpec<AssetRecord> = PageSpec {
    table: &ASSETS,
    filter: "deleted_revision IS NULL AND (code,id)>(?1,?2) ORDER BY code,id LIMIT ?3",
};

const ONCHAIN_SOURCE_PAGE: PageSpec<OnchainSourceRecord> = PageSpec {
    table: &ONCHAIN_SOURCES,
    filter: "deleted_revision IS NULL AND id>?1 ORDER BY id LIMIT ?2",
};

fn read_page<T>(
    connection: &rusqlite::Connection,
    spec: &PageSpec<T>,
    key: &[&dyn rusqlite::ToSql],
    limit: PageLimit,
) -> Result<(Vec<T>, bool), StorageError> {
    let row_limit = usize::try_from(limit.rows()).map_err(StorageError::invalid_because(
        "catalogue page row limit is not representable",
    ))?;
    let fetch = u64::from(limit.rows()) + 1;
    let mut items = spec.table.read_all(
        connection,
        spec.filter,
        rusqlite::params_from_iter(crate::codec::with_limit(key, &fetch)),
    )?;
    let more = items.len() > row_limit;
    items.truncate(row_limit);
    Ok((items, more))
}

impl SqliteReadView {
    fn read_id_cursor_page<T, C, Tag: clams_ledger::UuidIdTag>(
        &self,
        spec: &PageSpec<T>,
        query: &'static str,
        cursor: Option<(&str, clams_ledger::Revision, &str)>,
        prefix_key: &[&dyn rusqlite::ToSql],
        limit: PageLimit,
        cursor_after: impl FnOnce(&T) -> C,
    ) -> Result<Page<T, C>, StorageError> {
        let after_blob = Self::cursor_id_blob::<Tag>(cursor.map(|(_, _, id)| id), query)?;
        let mut keys = Vec::with_capacity(prefix_key.len().saturating_add(1));
        keys.extend_from_slice(prefix_key);
        keys.push(&after_blob);
        self.read_cursor_page(
            spec,
            (
                query,
                cursor.map(|(root_id, data_revision, _)| (root_id, data_revision)),
            ),
            &keys,
            limit,
            cursor_after,
        )
    }

    fn read_cursor_page<T, C>(
        &self,
        spec: &PageSpec<T>,
        resume: (&'static str, Option<(&str, clams_ledger::Revision)>),
        key: &[&dyn rusqlite::ToSql],
        limit: PageLimit,
        cursor_after: impl FnOnce(&T) -> C,
    ) -> Result<Page<T, C>, StorageError> {
        if let (query, Some((root_id, data_revision))) = resume {
            self.check_cursor(root_id, data_revision, query)?;
        }
        let (items, more) = read_page::<T>(&self.connection, spec, key, limit)?;
        let next = if more {
            items.last().map(cursor_after)
        } else {
            None
        };
        Ok(Page { items, next })
    }

    fn blob_batch<T>(
        &self,
        table: &RecordTable<T>,
        ids: &[[u8; 16]],
        limit: PageLimit,
    ) -> Result<Vec<Option<T>>, StorageError> {
        batch_records(&self.connection, table, ids, limit)
    }

    fn cursor_id_blob<Tag: clams_ledger::UuidIdTag>(
        cursor_id: Option<&str>,
        query: &'static str,
    ) -> Result<Vec<u8>, StorageError> {
        let Some(text) = cursor_id else {
            return Ok(Vec::new());
        };
        text.parse::<clams_ledger::UuidId<Tag>>()
            .map(|id| id.to_bytes().to_vec())
            .map_err(|error| StorageError::InvalidCursor {
                query,
                source: Some(Box::new(error)),
            })
    }

    fn check_cursor(
        &self,
        root_id: &str,
        data_revision: clams_ledger::Revision,
        query: &'static str,
    ) -> Result<(), StorageError> {
        if root_id != self.root.root_id.to_string() || data_revision != self.root.data_revision {
            return Err(StorageError::stale_cursor(query));
        }
        Ok(())
    }
}

impl SqliteReadView {
    #[doc = r" Reads the retained last definition of an account removed from the live chart."]
    #[doc = r" This does not authorize choosing that identity as a new classification target."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns corruption or adapter errors while reading the retained record."]
    pub fn retired_account(&self, id: AccountId) -> Result<Option<AccountRecord>, StorageError> {
        super::historical::retired_account(&self.connection, id)
    }
    #[doc = r" Reads up to two retired accounts whose retained label is exactly `label`, in identity order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns corruption or adapter errors while reading the retained records."]
    pub fn retired_accounts_labelled(
        &self,
        label: &str,
    ) -> Result<Vec<AccountRecord>, StorageError> {
        super::historical::retired_accounts_labelled(&self.connection, label)
    }
    #[doc = r" Reports whether an onchain source identity was deleted; deleted identities are never reused."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter errors if the retained tombstone cannot be read."]
    pub fn retired_onchain_source_exists(&self, id: OnchainSourceId) -> Result<bool, StorageError> {
        super::onchain::retired(&self.connection, id)
    }
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for malformed lookup identities, or adapter/corruption errors if the committed catalogue record cannot be read."]
    pub fn account(&self, id: AccountId) -> Result<Option<AccountRecord>, StorageError> {
        account(&self.connection, id)
    }
    #[doc = r" Preserves request order, duplicates, and missing positions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-request/cursor or limit errors when the requested catalogue page cannot be covered, and adapter/corruption errors if retained definitions cannot be read."]
    pub fn accounts_batch(
        &self,
        ids: &[AccountId],
        limit: PageLimit,
    ) -> Result<Vec<Option<AccountRecord>>, StorageError> {
        let blobs: Vec<[u8; 16]> = ids.iter().map(|id| id.to_bytes()).collect();
        self.blob_batch(&ACCOUNTS, &blobs, limit)
    }
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-request/cursor or limit errors when the requested catalogue page cannot be covered, and adapter/corruption errors if retained definitions cannot be read."]
    pub fn accounts(
        &self,
        cursor: Option<&AccountCursor>,
        limit: PageLimit,
    ) -> Result<Page<AccountRecord, AccountCursor>, StorageError> {
        let order = cursor.map_or(i64::MIN, |v| v.order);
        self.read_id_cursor_page::<_, _, clams_ledger::AccountIdTag>(
            &ACCOUNT_PAGE,
            "accounts",
            cursor.map(|c| (c.root_id.as_str(), c.data_revision, c.after_id.as_str())),
            &[&order],
            limit,
            |v: &AccountRecord| AccountCursor {
                root_id: self.root.root_id.to_string(),
                data_revision: self.root.data_revision,
                order: v.definition.order,
                after_id: v.definition.id.to_string(),
            },
        )
    }
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for malformed lookup identities, or adapter/corruption errors if the committed catalogue record cannot be read."]
    pub fn asset(&self, id: AssetId) -> Result<Option<AssetRecord>, StorageError> {
        asset(&self.connection, id)
    }
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-request/cursor or limit errors when the requested catalogue page cannot be covered, and adapter/corruption errors if retained definitions cannot be read."]
    pub fn assets_batch(
        &self,
        ids: &[AssetId],
        limit: PageLimit,
    ) -> Result<Vec<Option<AssetRecord>>, StorageError> {
        let blobs: Vec<[u8; 16]> = ids.iter().map(|id| id.to_bytes()).collect();
        self.blob_batch(&ASSETS, &blobs, limit)
    }
    #[doc = r" Lists assets deterministically by canonical code and identity."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-request/cursor or limit errors when the requested catalogue page cannot be covered, and adapter/corruption errors if retained definitions cannot be read."]
    pub fn assets(
        &self,
        cursor: Option<&AssetCursor>,
        limit: PageLimit,
    ) -> Result<Page<AssetRecord, AssetCursor>, StorageError> {
        let code = cursor.map_or("", |value| value.canonical_code.as_str());
        self.read_id_cursor_page::<_, _, clams_ledger::AssetIdTag>(
            &ASSET_PAGE,
            "assets",
            cursor.map(|c| (c.root_id.as_str(), c.data_revision, c.after_id.as_str())),
            &[&code],
            limit,
            |last: &AssetRecord| AssetCursor {
                root_id: self.root.root_id.to_string(),
                data_revision: self.root.data_revision,
                canonical_code: last.definition.code.clone(),
                after_id: last.definition.id.to_string(),
            },
        )
    }
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for malformed lookup identities, or adapter/corruption errors if the committed catalogue record cannot be read."]
    pub fn asset_by_code(&self, code: &str) -> Result<Option<AssetRecord>, StorageError> {
        if code.len() > 64 {
            return Err(invalid("asset code too long"));
        }
        ASSETS.read_one(
            &self.connection,
            "code=?1 AND deleted_revision IS NULL",
            params![code],
        )
    }
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for malformed lookup identities, or adapter/corruption errors if the committed catalogue record cannot be read."]
    pub fn asset_by_reference(
        &self,
        reference: &AssetReference,
    ) -> Result<Option<AssetRecord>, StorageError> {
        reference.validate()?;
        asset_by_reference(&self.connection, reference)
    }
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for malformed lookup identities, or adapter/corruption errors if the committed catalogue record cannot be read."]
    pub fn connection_configuration(
        &self,
        id: ConnectionId,
    ) -> Result<Option<ConnectionConfigurationRecord>, StorageError> {
        configuration(&self.connection, id)
    }
    #[doc = r" Preserves request order, duplicates, and missing positions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-request/cursor or limit errors when the requested catalogue page cannot be covered, and adapter/corruption errors if retained definitions cannot be read."]
    pub fn connection_configurations_batch(
        &self,
        ids: &[ConnectionId],
        limit: PageLimit,
    ) -> Result<Vec<Option<ConnectionConfigurationRecord>>, StorageError> {
        batch_json_connections(&self.connection, ids, limit)
    }
    #[doc = r" Returns the connection that first claimed one native Lightning node."]
    #[doc = r" The claim outlives detaching and reconfiguring that connection; deleting the connection releases it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter or corruption errors if the retained claim cannot be read."]
    pub fn lightning_node_source_owner(
        &self,
        namespace: &LightningNodeSourceNamespace,
    ) -> Result<Option<ConnectionId>, StorageError> {
        super::source_reservations::lightning_owner(&self.connection, namespace)
    }
    #[doc = r" Returns the connection that first claimed one NWC source namespace."]
    #[doc = r" The claim outlives detaching and reconfiguring that connection; deleting the connection releases it."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns adapter or corruption errors if the retained claim cannot be read."]
    pub fn nwc_source_owner(
        &self,
        namespace: &NwcSourceNamespace,
    ) -> Result<Option<ConnectionId>, StorageError> {
        super::source_reservations::nwc_owner(&self.connection, namespace)
    }
    #[doc = r" Returns the owners of the claims on any of `watched`, in the set's canonical order."]
    #[doc = r" Unclaimed sources are omitted, so an empty result means none is watched."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for a malformed set, or adapter errors if a claim cannot be read."]
    pub fn watched_source_owners(
        &self,
        watched: &WatchedSources,
    ) -> Result<Vec<ConnectionId>, StorageError> {
        super::source_reservations::watched_owners(&self.connection, watched)
    }
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for malformed lookup identities, or adapter/corruption errors if the committed catalogue record cannot be read."]
    pub fn onchain_source(
        &self,
        id: OnchainSourceId,
    ) -> Result<Option<OnchainSourceRecord>, StorageError> {
        onchain_source(&self.connection, id)
    }
    #[doc = r" Reads the live onchain source whose label is exactly `label`; labels are unique."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid input for an oversized label, or adapter/corruption errors if the"]
    #[doc = r" committed record cannot be read."]
    pub fn onchain_source_by_label(
        &self,
        label: &str,
    ) -> Result<Option<OnchainSourceRecord>, StorageError> {
        if label.len() > crate::api::catalogue::MAX_ONCHAIN_SOURCE_LABEL_BYTES {
            return Err(invalid("onchain source label too long"));
        }
        ONCHAIN_SOURCES.read_one(
            &self.connection,
            "label=?1 AND deleted_revision IS NULL",
            params![label],
        )
    }
    #[doc = r" Preserves request order, duplicates, and missing positions."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-request/cursor or limit errors when the requested catalogue page cannot be covered, and adapter/corruption errors if retained definitions cannot be read."]
    pub fn onchain_sources_batch(
        &self,
        ids: &[OnchainSourceId],
        limit: PageLimit,
    ) -> Result<Vec<Option<OnchainSourceRecord>>, StorageError> {
        let blobs: Vec<[u8; 16]> = ids.iter().map(|id| id.to_bytes()).collect();
        self.blob_batch(&ONCHAIN_SOURCES, &blobs, limit)
    }
    #[doc = r" Lists onchain sources by stable identity."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-request/cursor or limit errors when the requested catalogue page cannot be covered, and adapter/corruption errors if retained definitions cannot be read."]
    pub fn onchain_sources(
        &self,
        cursor: Option<&OnchainSourceCursor>,
        limit: PageLimit,
    ) -> Result<Page<OnchainSourceRecord, OnchainSourceCursor>, StorageError> {
        self.read_id_cursor_page::<_, _, clams_ledger::OnchainSourceIdTag>(
            &ONCHAIN_SOURCE_PAGE,
            "onchain sources",
            cursor.map(|c| (c.root_id.as_str(), c.data_revision, c.after_id.as_str())),
            &[],
            limit,
            |record: &OnchainSourceRecord| OnchainSourceCursor {
                root_id: self.root.root_id.to_string(),
                data_revision: self.root.data_revision,
                after_id: record.definition.id.to_string(),
            },
        )
    }
}
