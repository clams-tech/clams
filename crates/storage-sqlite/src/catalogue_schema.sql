
CREATE TABLE catalogue_accounts (
 id BLOB PRIMARY KEY CHECK(length(id) = 16), semantic_key TEXT NOT NULL,
 parent_id BLOB CHECK(parent_id IS NULL OR length(parent_id) = 16) REFERENCES catalogue_accounts(id) DEFERRABLE INITIALLY DEFERRED,
 label TEXT NOT NULL, description TEXT, kind TEXT NOT NULL, normal_balance TEXT NOT NULL, origin TEXT NOT NULL,
 sort_order INTEGER NOT NULL, revision INTEGER NOT NULL CHECK(revision > 0),
 deleted_revision INTEGER CHECK(deleted_revision IS NULL OR deleted_revision > 0)
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX catalogue_accounts_live_key ON catalogue_accounts(semantic_key) WHERE deleted_revision IS NULL;
CREATE INDEX catalogue_accounts_order ON catalogue_accounts(sort_order, id) WHERE deleted_revision IS NULL;
CREATE INDEX catalogue_accounts_parent ON catalogue_accounts(parent_id, id) WHERE deleted_revision IS NULL;
CREATE TABLE catalogue_assets (
 id BLOB PRIMARY KEY CHECK(length(id) = 16), code TEXT NOT NULL, label TEXT NOT NULL, unit TEXT NOT NULL,
 precision INTEGER NOT NULL, display_precision INTEGER NOT NULL, class TEXT NOT NULL,
 valuation TEXT NOT NULL,
 valuation_asset BLOB CHECK(valuation_asset IS NULL OR length(valuation_asset) = 16) REFERENCES catalogue_assets(id) DEFERRABLE INITIALLY DEFERRED,
 valuation_value TEXT,
 issuer_code TEXT, issuer_name TEXT, revision INTEGER NOT NULL CHECK(revision > 0),
 deleted_revision INTEGER CHECK(deleted_revision IS NULL OR deleted_revision > 0)
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX catalogue_assets_live_code ON catalogue_assets(code) WHERE deleted_revision IS NULL;
CREATE TABLE catalogue_asset_references (
 asset_id BLOB NOT NULL CHECK(length(asset_id) = 16) REFERENCES catalogue_assets(id) ON DELETE CASCADE,
 is_primary INTEGER NOT NULL CHECK(is_primary IN (0,1)),
 kind TEXT NOT NULL, network TEXT, identity TEXT NOT NULL
) STRICT;
CREATE UNIQUE INDEX catalogue_asset_reference_scoped ON catalogue_asset_references(kind, network, identity) WHERE network IS NOT NULL;
CREATE UNIQUE INDEX catalogue_asset_reference_unscoped ON catalogue_asset_references(kind, identity) WHERE network IS NULL;
CREATE INDEX catalogue_asset_reference_owner ON catalogue_asset_references(asset_id);
CREATE TABLE catalogue_onchain_sources (
 id BLOB PRIMARY KEY CHECK(length(id) = 16), label TEXT NOT NULL, chain TEXT NOT NULL CHECK(length(chain) BETWEEN 1 AND 32), kind TEXT NOT NULL, target TEXT NOT NULL,
 timeout_seconds INTEGER NOT NULL CHECK(timeout_seconds > 0), cookie_path TEXT, revision INTEGER NOT NULL CHECK(revision > 0),
 deleted_revision INTEGER CHECK(deleted_revision IS NULL OR deleted_revision > 0),
 tls_mode TEXT CHECK(tls_mode IS NULL OR length(tls_mode) BETWEEN 1 AND 64), tls_certificate BLOB,
 CHECK((tls_mode IS NULL) = (tls_certificate IS NULL))
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX catalogue_onchain_sources_live_label ON catalogue_onchain_sources(label) WHERE deleted_revision IS NULL;
CREATE UNIQUE INDEX catalogue_onchain_sources_live_target ON catalogue_onchain_sources(kind, target) WHERE deleted_revision IS NULL;
CREATE TABLE catalogue_connection_configurations (
 id BLOB PRIMARY KEY CHECK(length(id) = 16) REFERENCES connections(id), revision INTEGER NOT NULL CHECK(revision > 0),
 record_json BLOB NOT NULL, deleted_revision INTEGER CHECK(deleted_revision IS NULL OR deleted_revision > 0)
) STRICT, WITHOUT ROWID;
CREATE TABLE source_identity_reservations (
 kind TEXT NOT NULL,
 identity TEXT NOT NULL,
 owner_connection_id BLOB NOT NULL CHECK(length(owner_connection_id) = 16) REFERENCES connections(id),
 PRIMARY KEY(kind, identity)
) STRICT, WITHOUT ROWID;
CREATE INDEX source_identity_reservations_owner ON source_identity_reservations(owner_connection_id, kind);
