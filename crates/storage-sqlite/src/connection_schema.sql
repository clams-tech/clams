CREATE TABLE connections (
    id BLOB PRIMARY KEY CHECK (length(id) = 16),
    kind TEXT NOT NULL CHECK (kind IN (
        'core-ln', 'lnd', 'nwc', 'xpub', 'descriptor', 'address', 'phoenix',
        'custom', 'river', 'liquid-descriptor', 'phoenixd', 'plugin'
    )),
    config_reference TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (generation > 0),
    state INTEGER NOT NULL CHECK (state IN (1, 2)),
    data_revision INTEGER NOT NULL DEFAULT 0 CHECK (data_revision >= 0),
    removal_revision INTEGER NOT NULL DEFAULT 0 CHECK (removal_revision >= 0),
    network TEXT CHECK (network IS NULL
        OR (kind = 'nwc' AND network IN ('bitcoin', 'testnet', 'signet', 'regtest'))
        OR (kind IN ('custom', 'address', 'xpub', 'descriptor', 'lnd', 'core-ln') AND network IN ('bitcoin', 'testnet', 'testnet4', 'signet', 'regtest'))
        OR (kind = 'liquid-descriptor' AND length(network) = 64 AND network NOT GLOB '*[^0-9a-f]*')),
    plugin_id TEXT CHECK (plugin_id IS NULL
        OR (length(plugin_id) BETWEEN 1 AND 64 AND plugin_id GLOB '[a-z]*' AND plugin_id NOT GLOB '*[^a-z0-9-]*')),
    CHECK ((kind = 'plugin') = (plugin_id IS NOT NULL))
) STRICT, WITHOUT ROWID;
CREATE TABLE connection_material (
    connection_id BLOB PRIMARY KEY REFERENCES connections(id) ON DELETE CASCADE,
    generation INTEGER NOT NULL CHECK(generation > 0),
    configuration_revision INTEGER NOT NULL CHECK(configuration_revision > 0),
    source_id TEXT,
    source_revision INTEGER CHECK(source_revision IS NULL OR source_revision > 0),
    rune BLOB, macaroon BLOB, lnc_pairing BLOB, client_secret BLOB,
    password BLOB, ca BLOB, rpc_cookie BLOB, liquid_viewing BLOB, plugin_secret BLOB,
    CHECK((source_id IS NULL) = (source_revision IS NULL)),
    CHECK(rpc_cookie IS NULL OR source_id IS NOT NULL),
    CHECK(macaroon IS NULL OR lnc_pairing IS NULL)
) STRICT, WITHOUT ROWID;
CREATE INDEX connection_material_source ON connection_material(source_id) WHERE source_id IS NOT NULL;
