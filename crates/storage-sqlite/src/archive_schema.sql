CREATE TABLE chain_transactions (
    network TEXT NOT NULL,
    txid BLOB NOT NULL CHECK (length(txid) = 32),
    tx BLOB NOT NULL CHECK (length(tx) > 0),
    PRIMARY KEY (network, txid)
) STRICT, WITHOUT ROWID;

CREATE TABLE chain_headers (
    network TEXT NOT NULL,
    height INTEGER NOT NULL CHECK (height >= 0),
    hash BLOB NOT NULL CHECK (length(hash) = 32),
    time INTEGER NOT NULL CHECK (time >= 0),
    header BLOB CHECK (header IS NULL OR length(header) = 80),
    PRIMARY KEY (network, height)
) STRICT;

CREATE TABLE chain_prevouts (
    network TEXT NOT NULL,
    txid BLOB NOT NULL CHECK (length(txid) = 32),
    vout INTEGER NOT NULL CHECK (vout >= 0),
    value INTEGER NOT NULL CHECK (value >= 0),
    wallet_opened INTEGER NOT NULL DEFAULT 0 CHECK (wallet_opened IN (0,1)),
    native_asset BLOB CHECK (native_asset IS NULL OR length(native_asset) = 32),
    script BLOB NOT NULL,
    PRIMARY KEY (network, txid, vout)
) STRICT, WITHOUT ROWID;

CREATE TABLE connection_transactions (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    txid BLOB NOT NULL CHECK (length(txid) = 32),
    height INTEGER NOT NULL CHECK (height >= 0),
    revision INTEGER NOT NULL CHECK (revision > 0),
    statement_hash BLOB CHECK (statement_hash IS NULL OR length(statement_hash) = 32),
    statement_time INTEGER CHECK (statement_time IS NULL OR statement_time >= 0),
    CHECK ((statement_hash IS NULL) = (statement_time IS NULL)),
    PRIMARY KEY (connection_id, txid)
) STRICT, WITHOUT ROWID;

CREATE INDEX statement_transactions_by_height ON connection_transactions(height, connection_id) WHERE statement_hash IS NOT NULL;

CREATE INDEX connection_transactions_by_height
    ON connection_transactions(connection_id, height, txid);

CREATE INDEX connection_transactions_by_revision
    ON connection_transactions(connection_id, revision);

CREATE TABLE watched_scripts (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    member INTEGER NOT NULL CHECK (member >= 0),
    idx INTEGER NOT NULL CHECK (idx >= 0),
    script_hash BLOB NOT NULL CHECK (length(script_hash) = 32),
    script BLOB NOT NULL,
    status BLOB,
    PRIMARY KEY (connection_id, member, idx)
) STRICT, WITHOUT ROWID;
CREATE INDEX watched_scripts_script ON watched_scripts(connection_id, script);

CREATE TABLE scan_frontier (
    connection_id BLOB PRIMARY KEY REFERENCES connections(id),
    tip_height INTEGER CHECK (tip_height IS NULL OR tip_height >= 0),
    tip_hash BLOB CHECK (tip_hash IS NULL OR length(tip_hash) = 32),
    coverage INTEGER NOT NULL CHECK (coverage IN (1, 2)),
    stop_reason INTEGER NOT NULL CHECK (stop_reason >= 0),
    completed_at INTEGER CHECK (completed_at IS NULL OR completed_at >= 0)
) STRICT;

CREATE TABLE scan_frontier_members (
    connection_id BLOB NOT NULL REFERENCES scan_frontier(connection_id) ON DELETE CASCADE,
    member INTEGER NOT NULL CHECK (member >= 0),
    next_index INTEGER NOT NULL CHECK (next_index >= 0),
    unused_gap INTEGER NOT NULL CHECK (unused_gap >= 0),
    PRIMARY KEY (connection_id, member)
) STRICT, WITHOUT ROWID;

CREATE TABLE source_cursors (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    stream TEXT NOT NULL CHECK (length(stream) BETWEEN 1 AND 64),
    cursor BLOB NOT NULL,
    PRIMARY KEY (connection_id, stream)
) STRICT, WITHOUT ROWID;

CREATE TABLE ln_invoices (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 128),
    payment_hash BLOB CHECK (payment_hash IS NULL OR length(payment_hash) = 32),
    state INTEGER NOT NULL CHECK (state >= 0),
    amount_msat INTEGER CHECK (amount_msat IS NULL OR amount_msat >= 0),
    received_msat INTEGER CHECK (received_msat IS NULL OR received_msat >= 0),
    created_at INTEGER NOT NULL CHECK (created_at >= 0),
    settled_at INTEGER CHECK (settled_at IS NULL OR settled_at >= 0),
    provider_index INTEGER CHECK (provider_index IS NULL OR provider_index >= 0),
    amp_set_id BLOB CHECK (amp_set_id IS NULL OR length(amp_set_id) = 32),
    amp_payment_address BLOB CHECK (amp_payment_address IS NULL OR (amp_set_id IS NOT NULL AND length(amp_payment_address) = 32)),
    record BLOB NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (connection_id, provider_id)
) STRICT;
CREATE INDEX ln_invoices_by_revision ON ln_invoices(connection_id, revision);
CREATE INDEX ln_invoices_open ON ln_invoices(connection_id, provider_index) WHERE state IN (0, 3) AND provider_index IS NOT NULL;
CREATE INDEX ln_invoices_unhashed ON ln_invoices(connection_id, provider_id) WHERE payment_hash IS NULL;

CREATE TABLE ln_payments (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 128),
    payment_hash BLOB CHECK (payment_hash IS NULL OR length(payment_hash) = 32),
    group_id BLOB,
    part_id BLOB,
    state INTEGER NOT NULL CHECK (state >= 0),
    amount_msat INTEGER CHECK (amount_msat IS NULL OR amount_msat >= 0),
    sent_msat INTEGER CHECK (sent_msat IS NULL OR sent_msat >= 0),
    fee_msat INTEGER CHECK (fee_msat IS NULL OR fee_msat >= 0),
    created_at INTEGER NOT NULL CHECK (created_at >= 0),
    completed_at INTEGER CHECK (completed_at IS NULL OR completed_at >= 0),
    provider_index INTEGER CHECK (provider_index IS NULL OR provider_index >= 0),
    record BLOB NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (connection_id, provider_id)
) STRICT;
CREATE INDEX ln_payments_by_revision ON ln_payments(connection_id, revision);
CREATE INDEX ln_payments_in_flight ON ln_payments(connection_id, provider_index) WHERE state IN (0) AND provider_index IS NOT NULL;
CREATE INDEX ln_payments_unhashed ON ln_payments(connection_id, provider_id) WHERE payment_hash IS NULL;

CREATE TABLE ln_htlcs (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    kind INTEGER NOT NULL CHECK (kind IN (0, 1)),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 128),
    position INTEGER NOT NULL CHECK (position >= 0),
    channel_id BLOB NOT NULL CHECK (length(channel_id) BETWEEN 1 AND 128),
    amount_msat INTEGER NOT NULL CHECK (amount_msat >= 0),
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (connection_id, kind, provider_id, position)
) STRICT, WITHOUT ROWID;
CREATE INDEX ln_htlcs_by_channel ON ln_htlcs(connection_id, channel_id, revision);
CREATE INDEX ln_htlcs_channel_flow ON ln_htlcs(connection_id, channel_id, kind, amount_msat);

CREATE TABLE ln_forwards (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 128),
    state INTEGER NOT NULL CHECK (state >= 0),
    in_channel BLOB,
    out_channel BLOB,
    in_msat INTEGER NOT NULL CHECK (in_msat >= 0),
    out_msat INTEGER CHECK (out_msat IS NULL OR out_msat >= 0),
    fee_msat INTEGER CHECK (fee_msat IS NULL OR fee_msat >= 0),
    received_at INTEGER NOT NULL CHECK (received_at >= 0),
    resolved_at INTEGER CHECK (resolved_at IS NULL OR resolved_at >= 0),
    provider_index INTEGER CHECK (provider_index IS NULL OR provider_index >= 0),
    record BLOB NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (connection_id, provider_id)
) STRICT;
CREATE INDEX ln_forwards_by_revision ON ln_forwards(connection_id, revision);
CREATE INDEX ln_forwards_by_in_channel ON ln_forwards(connection_id, in_channel, revision);
CREATE INDEX ln_forwards_by_out_channel ON ln_forwards(connection_id, out_channel, revision);
CREATE INDEX ln_forwards_in_flow ON ln_forwards(connection_id, in_channel, state, in_msat, fee_msat);
CREATE INDEX ln_forwards_out_flow ON ln_forwards(connection_id, out_channel, state, out_msat, fee_msat);

CREATE TABLE ln_channel_moves (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 128),
    channel_id BLOB,
    kind INTEGER NOT NULL CHECK (kind >= 0),
    credit_msat INTEGER NOT NULL CHECK (credit_msat >= 0),
    debit_msat INTEGER NOT NULL CHECK (debit_msat >= 0),
    fee_msat INTEGER CHECK (fee_msat IS NULL OR fee_msat >= 0),
    payment_hash BLOB CHECK (payment_hash IS NULL OR length(payment_hash) = 32),
    group_id BLOB,
    part_id BLOB,
    occurred_at INTEGER NOT NULL CHECK (occurred_at >= 0),
    provider_index INTEGER CHECK (provider_index IS NULL OR provider_index >= 0),
    record BLOB NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (connection_id, provider_id)
) STRICT;
CREATE INDEX ln_channel_moves_by_revision ON ln_channel_moves(connection_id, revision);

CREATE TABLE ln_chain_moves (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 128),
    kind INTEGER NOT NULL CHECK (kind >= 0),
    credit_msat INTEGER NOT NULL CHECK (credit_msat >= 0),
    debit_msat INTEGER NOT NULL CHECK (debit_msat >= 0),
    txid BLOB CHECK (txid IS NULL OR length(txid) = 32),
    vout INTEGER CHECK (vout IS NULL OR vout >= 0),
    height INTEGER CHECK (height IS NULL OR height >= 0),
    block_hash BLOB CHECK (block_hash IS NULL OR length(block_hash) = 32),
    occurred_at INTEGER NOT NULL CHECK (occurred_at >= 0),
    provider_index INTEGER CHECK (provider_index IS NULL OR provider_index >= 0),
    record BLOB NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (connection_id, provider_id)
) STRICT;
CREATE INDEX ln_chain_moves_by_revision ON ln_chain_moves(connection_id, revision);
CREATE INDEX ln_chain_moves_by_kind_id ON ln_chain_moves(connection_id, kind, provider_id);

CREATE TABLE ln_channels (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 128),
    state INTEGER NOT NULL CHECK (state >= 0),
    funding_txid BLOB CHECK (funding_txid IS NULL OR length(funding_txid) = 32),
    funding_vout INTEGER CHECK (funding_vout IS NULL OR funding_vout >= 0),
    capacity_sat INTEGER CHECK (capacity_sat IS NULL OR capacity_sat >= 0),
    opener INTEGER CHECK (opener IS NULL OR opener >= 0),
    push_sat INTEGER CHECK (push_sat IS NULL OR push_sat >= 0),
    opened_height INTEGER CHECK (opened_height IS NULL OR opened_height >= 0),
    closed_height INTEGER CHECK (closed_height IS NULL OR closed_height >= 0),
    closing_txid BLOB CHECK (closing_txid IS NULL OR length(closing_txid) = 32),
    channel_id BLOB CHECK (channel_id IS NULL OR length(channel_id) BETWEEN 1 AND 128),
    remote_node TEXT,
    record BLOB NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (connection_id, provider_id)
) STRICT;
CREATE INDEX ln_channels_by_revision ON ln_channels(connection_id, revision);

CREATE TABLE nwc_transactions (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 256),
    direction INTEGER NOT NULL CHECK (direction IN (1, 2, 3)),
    state INTEGER NOT NULL CHECK (state BETWEEN 0 AND 6),
    payment_hash BLOB CHECK (payment_hash IS NULL OR length(payment_hash) = 32),
    amount_msat INTEGER NOT NULL CHECK (amount_msat >= 0),
    fees_paid_msat INTEGER CHECK (fees_paid_msat IS NULL OR fees_paid_msat >= 0),
    created_at INTEGER NOT NULL CHECK (created_at >= 0),
    settled_at INTEGER CHECK (settled_at IS NULL OR settled_at >= 0),
    record BLOB NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (connection_id, provider_id)
) STRICT;
CREATE INDEX nwc_transactions_by_revision ON nwc_transactions(connection_id, revision);
CREATE INDEX nwc_transactions_open ON nwc_transactions(connection_id, created_at) WHERE state IN (0, 1);
CREATE INDEX nwc_transactions_by_created ON nwc_transactions(connection_id, created_at, provider_id);
CREATE INDEX nwc_transactions_unhashed ON nwc_transactions(connection_id, provider_id) WHERE payment_hash IS NULL;

CREATE TABLE phoenixd_payments (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 128),
    direction INTEGER NOT NULL CHECK (direction IN (1, 2)),
    subtype TEXT NOT NULL CHECK (length(subtype) BETWEEN 1 AND 64),
    supported INTEGER NOT NULL CHECK (supported IN (0, 1)),
    payment_hash BLOB CHECK (payment_hash IS NULL OR length(payment_hash) = 32),
    amount_msat INTEGER NOT NULL CHECK (amount_msat >= 0),
    fees_msat INTEGER CHECK (fees_msat IS NULL OR fees_msat >= 0),
    created_at INTEGER NOT NULL CHECK (created_at >= 0),
    completed_at INTEGER CHECK (completed_at IS NULL OR completed_at >= 0),
    created_at_ms INTEGER NOT NULL CHECK (created_at_ms >= 0),
    completed_at_ms INTEGER CHECK (completed_at_ms IS NULL OR completed_at_ms >= 0),
    record BLOB NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    CHECK (created_at = created_at_ms / 1000),
    CHECK ((completed_at IS NULL) = (completed_at_ms IS NULL) AND (completed_at IS NULL OR completed_at = completed_at_ms / 1000)),
    PRIMARY KEY (connection_id, provider_id)
) STRICT;
CREATE INDEX phoenixd_payments_by_revision ON phoenixd_payments(connection_id, revision);
CREATE INDEX phoenixd_payments_unhashed ON phoenixd_payments(connection_id, provider_id) WHERE payment_hash IS NULL;

CREATE TABLE liquid_transactions (
    network TEXT NOT NULL,
    txid BLOB NOT NULL CHECK (length(txid) = 32),
    tx BLOB NOT NULL CHECK (length(tx) > 0),
    PRIMARY KEY (network, txid)
) STRICT, WITHOUT ROWID;

CREATE TABLE liquid_headers (
    network TEXT NOT NULL,
    height INTEGER NOT NULL CHECK (height >= 0),
    hash BLOB NOT NULL CHECK (length(hash) = 32),
    time INTEGER NOT NULL CHECK (time >= 0),
    header BLOB,
    PRIMARY KEY (network, height)
) STRICT;

CREATE TABLE liquid_watched_scripts (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    member INTEGER NOT NULL CHECK (member >= 0),
    idx INTEGER NOT NULL CHECK (idx >= 0),
    script_hash BLOB NOT NULL CHECK (length(script_hash) = 32),
    script BLOB NOT NULL,
    status BLOB,
    PRIMARY KEY (connection_id, member, idx)
) STRICT, WITHOUT ROWID;
CREATE INDEX liquid_watched_scripts_script ON liquid_watched_scripts(connection_id, script);

CREATE TABLE connection_policies (
    connection_id BLOB PRIMARY KEY REFERENCES connections(id),
    revision INTEGER NOT NULL CHECK (revision > 0),
    record BLOB NOT NULL
) STRICT;

CREATE TABLE movements (
    movement_key INTEGER PRIMARY KEY,
    connection_id BLOB NOT NULL REFERENCES connections(id),
    movement_id BLOB NOT NULL CHECK (length(movement_id) BETWEEN 1 AND 257),
    origin_kind INTEGER NOT NULL CHECK (origin_kind >= 0),
    origin_prefixed INTEGER NOT NULL DEFAULT 0 CHECK (origin_prefixed IN (0, 1)),
    origin_override BLOB CHECK (origin_override IS NULL OR length(origin_override) BETWEEN 1 AND 256),
    occurred_at INTEGER NOT NULL CHECK (occurred_at >= 0),
    origin_id BLOB AS (COALESCE(origin_override, CASE WHEN origin_prefixed = 1 THEN substr(movement_id, 2) ELSE movement_id END)) VIRTUAL,
    UNIQUE (connection_id, movement_id)
) STRICT;
CREATE INDEX movements_by_occurred_at ON movements(connection_id, occurred_at);

CREATE TABLE movement_link_keys (
    movement_key INTEGER NOT NULL REFERENCES movements(movement_key) ON DELETE CASCADE,
    key_kind INTEGER NOT NULL CHECK (key_kind >= 0),
    key BLOB NOT NULL CHECK (length(key) BETWEEN 1 AND 128),
    PRIMARY KEY (movement_key, key_kind, key)
) STRICT, WITHOUT ROWID;

CREATE INDEX movement_link_keys_by_key
    ON movement_link_keys(key_kind, key);

CREATE TABLE instruments (
    instrument_key INTEGER PRIMARY KEY,
    connection_id BLOB NOT NULL CHECK (length(connection_id) = 16) REFERENCES connections(id),
    kind INTEGER NOT NULL CHECK (kind >= 0),
    provider_key BLOB NOT NULL CHECK (length(provider_key) <= 48),
    label TEXT,
    UNIQUE (connection_id, kind, provider_key)
) STRICT;

CREATE TABLE plugin_records (
    connection_id BLOB NOT NULL REFERENCES connections(id),
    provider_id BLOB NOT NULL CHECK (length(provider_id) BETWEEN 1 AND 256),
    record BLOB NOT NULL,
    mapping_version INTEGER NOT NULL CHECK (mapping_version BETWEEN 0 AND 4294967295),
    revision INTEGER NOT NULL CHECK (revision > 0),
    trade_settled_at INTEGER,
    trade_settled_nanos INTEGER CHECK (trade_settled_nanos BETWEEN 0 AND 999999999),
    trade_sold_asset BLOB CHECK (length(trade_sold_asset) = 16),
    trade_sold_amount BLOB CHECK (length(trade_sold_amount) = 16),
    trade_sold_precision INTEGER CHECK (trade_sold_precision BETWEEN 0 AND 28),
    trade_bought_asset BLOB CHECK (length(trade_bought_asset) = 16),
    trade_bought_amount BLOB CHECK (length(trade_bought_amount) = 16),
    trade_bought_precision INTEGER CHECK (trade_bought_precision BETWEEN 0 AND 28),
    transfer_settled_at INTEGER,
    transfer_settled_nanos INTEGER CHECK (transfer_settled_nanos BETWEEN 0 AND 999999999),
    transfer_direction INTEGER CHECK (transfer_direction IN (0, 1)),
    transfer_asset BLOB CHECK (length(transfer_asset) = 16),
    transfer_principal_mantissa BLOB CHECK (length(transfer_principal_mantissa) = 16),
    transfer_principal_precision INTEGER CHECK (transfer_principal_precision BETWEEN 0 AND 28),
    transfer_network TEXT CHECK (transfer_network IS NULL OR length(transfer_network) BETWEEN 1 AND 64),
    transfer_txid BLOB CHECK (length(transfer_txid) = 32),
    transfer_payment_hash BLOB CHECK (length(transfer_payment_hash) = 32),
    PRIMARY KEY (connection_id, provider_id),
    CHECK ((trade_settled_at IS NOT NULL) = (trade_settled_nanos IS NOT NULL) AND
           (trade_settled_at IS NOT NULL) = (trade_sold_asset IS NOT NULL) AND
           (trade_settled_at IS NOT NULL) = (trade_sold_amount IS NOT NULL) AND
           (trade_settled_at IS NOT NULL) = (trade_sold_precision IS NOT NULL) AND
           (trade_settled_at IS NOT NULL) = (trade_bought_asset IS NOT NULL) AND
           (trade_settled_at IS NOT NULL) = (trade_bought_amount IS NOT NULL) AND
           (trade_settled_at IS NOT NULL) = (trade_bought_precision IS NOT NULL)),
    CHECK ((transfer_settled_at IS NOT NULL) = (transfer_settled_nanos IS NOT NULL) AND
           (transfer_settled_at IS NOT NULL) = (transfer_direction IS NOT NULL) AND
           (transfer_settled_at IS NOT NULL) = (transfer_asset IS NOT NULL) AND
           (transfer_settled_at IS NOT NULL) = (transfer_principal_mantissa IS NOT NULL) AND
           (transfer_settled_at IS NOT NULL) = (transfer_principal_precision IS NOT NULL) AND
           (transfer_settled_at IS NOT NULL) = (transfer_network IS NOT NULL) AND
           (transfer_settled_at IS NOT NULL OR (transfer_txid IS NULL AND transfer_payment_hash IS NULL)) AND
           (transfer_txid IS NULL OR transfer_payment_hash IS NULL) AND
           (trade_settled_at IS NULL OR transfer_settled_at IS NULL))
) STRICT;
CREATE INDEX plugin_records_trades ON plugin_records(connection_id, provider_id) WHERE trade_settled_at IS NOT NULL;
CREATE INDEX plugin_records_transfers ON plugin_records(connection_id, provider_id) WHERE transfer_settled_at IS NOT NULL;
CREATE INDEX plugin_records_by_revision ON plugin_records(connection_id, revision);
CREATE INDEX plugin_records_mapping ON plugin_records(connection_id, mapping_version);

CREATE TABLE plugin_trade_charges (
    connection_id BLOB NOT NULL,
    provider_id BLOB NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 0),
    charge_id TEXT NOT NULL CHECK (length(charge_id) BETWEEN 1 AND 128),
    kind INTEGER NOT NULL CHECK (kind IN (0, 1)),
    asset BLOB NOT NULL CHECK (length(asset) = 16),
    amount BLOB NOT NULL CHECK (length(amount) = 16),
    precision INTEGER NOT NULL CHECK (precision BETWEEN 0 AND 28),
    PRIMARY KEY (connection_id, provider_id, position),
    FOREIGN KEY (connection_id, provider_id) REFERENCES plugin_records(connection_id, provider_id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;

CREATE TABLE managed_activities (
    connection_id BLOB NOT NULL,
    provider_id BLOB NOT NULL,
    occurred_at INTEGER NOT NULL,
    asset_id BLOB NOT NULL CHECK (length(asset_id) = 16),
    precision INTEGER NOT NULL CHECK (precision BETWEEN 0 AND 28),
    description TEXT CHECK (description IS NULL OR length(CAST(description AS BLOB)) <= 4096),
    revision INTEGER NOT NULL CHECK (revision > 0),
    PRIMARY KEY (connection_id, provider_id),
    FOREIGN KEY (connection_id, provider_id) REFERENCES plugin_records(connection_id, provider_id) ON DELETE CASCADE
) STRICT;

CREATE TABLE managed_activity_legs (
    connection_id BLOB NOT NULL,
    provider_id BLOB NOT NULL,
    leg_id TEXT NOT NULL CHECK (length(leg_id) BETWEEN 1 AND 128),
    target INTEGER NOT NULL CHECK (target >= 0),
    account_key TEXT,
    category TEXT,
    link_key TEXT,
    source_kind TEXT,
    increases_on INTEGER CHECK (increases_on IS NULL OR increases_on IN (0, 1)),
    effect INTEGER NOT NULL CHECK (effect IN (0, 1)),
    amount_mantissa BLOB NOT NULL CHECK (length(amount_mantissa) = 16),
    instrument_ref TEXT,
    PRIMARY KEY (connection_id, provider_id, leg_id),
    FOREIGN KEY (connection_id, provider_id) REFERENCES managed_activities(connection_id, provider_id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX managed_activity_legs_by_link_key ON managed_activity_legs(link_key) WHERE link_key IS NOT NULL;
