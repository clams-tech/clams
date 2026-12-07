CREATE TABLE connections (
    id BLOB PRIMARY KEY CHECK (length(id) = 16),
    kind TEXT NOT NULL CHECK (length(kind) BETWEEN 1 AND 32),
    config_reference TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (generation > 0),
    state INTEGER NOT NULL CHECK (state IN (1, 2)),
    data_revision INTEGER NOT NULL DEFAULT 0 CHECK (data_revision >= 0),
    removal_revision INTEGER NOT NULL DEFAULT 0 CHECK (removal_revision >= 0),
    network TEXT CHECK (network IS NULL OR length(network) BETWEEN 1 AND 64),
    plugin_id TEXT CHECK (plugin_id IS NULL
        OR (length(plugin_id) BETWEEN 1 AND 64 AND plugin_id GLOB '[a-z]*' AND plugin_id NOT GLOB '*[^a-z0-9-]*')),
    last_sync_error TEXT CHECK (last_sync_error IS NULL OR length(last_sync_error) BETWEEN 1 AND 512),
    last_sync_error_at INTEGER CHECK (last_sync_error_at IS NULL OR last_sync_error_at >= 0),
    CHECK ((kind = 'plugin') = (plugin_id IS NOT NULL)),
    CHECK ((last_sync_error IS NULL) = (last_sync_error_at IS NULL))
) STRICT, WITHOUT ROWID;
CREATE TABLE connection_material (
    connection_id BLOB PRIMARY KEY CHECK (length(connection_id) = 16) REFERENCES connections(id) ON DELETE CASCADE,
    generation INTEGER NOT NULL CHECK(generation > 0),
    configuration_revision INTEGER NOT NULL CHECK(configuration_revision > 0),
    source_id BLOB CHECK (source_id IS NULL OR length(source_id) = 16) REFERENCES catalogue_onchain_sources(id),
    source_revision INTEGER CHECK(source_revision IS NULL OR source_revision > 0),
    CHECK((source_id IS NULL) = (source_revision IS NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX connection_material_source ON connection_material(source_id) WHERE source_id IS NOT NULL;
CREATE TABLE connection_material_secrets (
    connection_id BLOB NOT NULL CHECK (length(connection_id) = 16) REFERENCES connection_material(connection_id) ON DELETE CASCADE,
    kind INTEGER NOT NULL CHECK (kind >= 1),
    value BLOB NOT NULL,
    PRIMARY KEY (connection_id, kind)
) STRICT, WITHOUT ROWID;
