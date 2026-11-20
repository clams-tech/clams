
CREATE TABLE catalogue_accounts (
 id TEXT PRIMARY KEY, semantic_key TEXT NOT NULL, parent_id TEXT,
 label TEXT NOT NULL, description TEXT, kind TEXT NOT NULL, normal_balance TEXT NOT NULL, origin TEXT NOT NULL,
 sort_order INTEGER NOT NULL, revision INTEGER NOT NULL CHECK(revision > 0),
 deleted_at INTEGER CHECK(deleted_at IS NULL OR deleted_at > 0)
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX catalogue_accounts_live_key ON catalogue_accounts(semantic_key) WHERE deleted_at IS NULL;
CREATE INDEX catalogue_accounts_order ON catalogue_accounts(sort_order, id) WHERE deleted_at IS NULL;
CREATE INDEX catalogue_accounts_parent ON catalogue_accounts(parent_id, id) WHERE deleted_at IS NULL;
CREATE TABLE catalogue_assets (
 id TEXT PRIMARY KEY, code TEXT NOT NULL, label TEXT NOT NULL, unit TEXT NOT NULL,
 precision INTEGER NOT NULL, display_precision INTEGER NOT NULL, class TEXT NOT NULL,
 valuation TEXT NOT NULL, valuation_asset TEXT, valuation_value TEXT,
 issuer_code TEXT, issuer_name TEXT, revision INTEGER NOT NULL CHECK(revision > 0),
 deleted_at INTEGER CHECK(deleted_at IS NULL OR deleted_at > 0)
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX catalogue_assets_live_code ON catalogue_assets(code) WHERE deleted_at IS NULL;
CREATE TABLE catalogue_asset_references (
 asset_id TEXT NOT NULL REFERENCES catalogue_assets(id) ON DELETE CASCADE,
 is_primary INTEGER NOT NULL CHECK(is_primary IN (0,1)),
 kind TEXT NOT NULL, network TEXT, identity TEXT NOT NULL
) STRICT;
CREATE UNIQUE INDEX catalogue_asset_reference_scoped ON catalogue_asset_references(kind, network, identity) WHERE network IS NOT NULL;
CREATE UNIQUE INDEX catalogue_asset_reference_unscoped ON catalogue_asset_references(kind, identity) WHERE network IS NULL;
CREATE INDEX catalogue_asset_reference_owner ON catalogue_asset_references(asset_id);
CREATE TABLE catalogue_onchain_sources (
 id TEXT PRIMARY KEY, label TEXT NOT NULL, chain TEXT NOT NULL CHECK(chain IN ('bitcoin','liquid')), kind TEXT NOT NULL, target TEXT NOT NULL,
 timeout_seconds INTEGER NOT NULL CHECK(timeout_seconds > 0), cookie_path TEXT, revision INTEGER NOT NULL CHECK(revision > 0),
 deleted_at INTEGER CHECK(deleted_at IS NULL OR deleted_at > 0),
 tls_mode TEXT, tls_certificate BLOB,
 CHECK((tls_mode IS NULL AND tls_certificate IS NULL) OR
       (tls_mode IS NOT NULL AND tls_mode IN ('custom-ca','pinned-certificate') AND tls_certificate IS NOT NULL))
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX catalogue_onchain_sources_live_label ON catalogue_onchain_sources(label) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX catalogue_onchain_sources_live_target ON catalogue_onchain_sources(kind, target) WHERE deleted_at IS NULL;
CREATE TABLE catalogue_connection_configurations (
 id BLOB PRIMARY KEY REFERENCES connections(id), revision INTEGER NOT NULL CHECK(revision > 0),
 record_json BLOB NOT NULL, deleted_at INTEGER CHECK(deleted_at IS NULL OR deleted_at > 0)
) STRICT, WITHOUT ROWID;
CREATE TABLE source_identity_reservations (
 kind TEXT NOT NULL,
 identity TEXT NOT NULL,
 owner_connection_id BLOB NOT NULL REFERENCES connections(id),
 PRIMARY KEY(kind, identity)
) STRICT, WITHOUT ROWID;
CREATE INDEX source_identity_reservations_owner ON source_identity_reservations(owner_connection_id, kind);
CREATE TABLE metadata_ownership (
 target_kind INTEGER NOT NULL CHECK(target_kind IN (1,2)), target_id TEXT NOT NULL,
 revision INTEGER NOT NULL CHECK(revision > 0), PRIMARY KEY(target_kind,target_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE metadata_owners (
 target_kind INTEGER NOT NULL, target_id TEXT NOT NULL,
 connection_id BLOB NOT NULL REFERENCES connections(id), PRIMARY KEY(target_kind,target_id,connection_id),
 FOREIGN KEY(target_kind,target_id) REFERENCES metadata_ownership(target_kind,target_id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX metadata_owners_connection ON metadata_owners(connection_id,target_kind,target_id);
CREATE TRIGGER metadata_last_owner_deleted AFTER DELETE ON metadata_owners BEGIN
 DELETE FROM metadata WHERE OLD.target_kind=1 AND id=OLD.target_id
  AND EXISTS(SELECT 1 FROM metadata_ownership WHERE target_kind=1 AND target_id=OLD.target_id)
  AND NOT EXISTS(SELECT 1 FROM metadata_owners WHERE target_kind=OLD.target_kind AND target_id=OLD.target_id);
 DELETE FROM event_metadata WHERE OLD.target_kind=2 AND event_id=OLD.target_id
  AND EXISTS(SELECT 1 FROM metadata_ownership WHERE target_kind=2 AND target_id=OLD.target_id)
  AND NOT EXISTS(SELECT 1 FROM metadata_owners WHERE target_kind=OLD.target_kind AND target_id=OLD.target_id)
  AND NOT EXISTS(SELECT 1 FROM journal_account_adjustments a WHERE a.event_id=event_metadata.event_id);
 DELETE FROM metadata_ownership WHERE target_kind=OLD.target_kind AND target_id=OLD.target_id
  AND NOT EXISTS(SELECT 1 FROM metadata_owners WHERE target_kind=OLD.target_kind AND target_id=OLD.target_id);
 UPDATE metadata_ownership SET revision=revision+1 WHERE target_kind=OLD.target_kind AND target_id=OLD.target_id;
END;
CREATE TRIGGER metadata_object_removed AFTER DELETE ON metadata BEGIN
 DELETE FROM metadata_ownership WHERE target_kind=1 AND target_id=OLD.id;
END;
CREATE TRIGGER metadata_event_removed AFTER DELETE ON event_metadata BEGIN
 UPDATE root_state SET journal_metadata_revision=data_revision WHERE singleton=1;
 DELETE FROM metadata_ownership WHERE target_kind=2 AND target_id=OLD.event_id;
END;
