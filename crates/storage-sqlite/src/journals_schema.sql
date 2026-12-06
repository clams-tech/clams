CREATE TABLE journals (
    journal_key INTEGER PRIMARY KEY,
    journal_id TEXT NOT NULL,
    canonical_entity_id TEXT NOT NULL,
    canonical_kind TEXT NOT NULL,
    timestamp_seconds INTEGER NOT NULL,
    timestamp_nanos INTEGER NOT NULL CHECK(timestamp_nanos BETWEEN 0 AND 999999999),
    kind TEXT NOT NULL,
    encoded_bytes INTEGER NOT NULL CHECK(encoded_bytes>0),
    row_count INTEGER NOT NULL CHECK(row_count>0),
    unit_kind INTEGER NOT NULL,
    unit_key BLOB NOT NULL,
    link_key BLOB,
    memo TEXT,
    label TEXT,
    payment_hash TEXT,
    counterparty_address TEXT
) STRICT;
CREATE TABLE issues (
    issue_key TEXT PRIMARY KEY,
    event_id TEXT,
    code INTEGER NOT NULL,
    unit_kind INTEGER NOT NULL,
    unit_key BLOB NOT NULL,
    connection_id BLOB CHECK(connection_id IS NULL OR length(connection_id)=16) REFERENCES connections(id),
    journal_id TEXT,
    detail BLOB NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX issues_by_event ON issues(event_id) WHERE event_id IS NOT NULL;
CREATE INDEX issues_by_unit ON issues(unit_kind, unit_key);
CREATE INDEX issues_by_connection ON issues(connection_id) WHERE connection_id IS NOT NULL;
CREATE INDEX issues_by_key_length ON issues(length(CAST(issue_key AS BLOB)), issue_key);
CREATE TABLE posting_lines (
    line_key INTEGER PRIMARY KEY,
    line_id TEXT NOT NULL UNIQUE
) STRICT;
CREATE TABLE postings (
    journal_key INTEGER NOT NULL REFERENCES journals(journal_key) ON DELETE CASCADE,
    line_key INTEGER NOT NULL REFERENCES posting_lines(line_key),
    account_id BLOB NOT NULL CHECK(length(account_id)=16),
    instrument_key INTEGER NOT NULL REFERENCES instruments(instrument_key),
    asset_id BLOB NOT NULL CHECK(length(asset_id)=16),
    side INTEGER NOT NULL CHECK(side IN (0,1)),
    amount_mantissa BLOB NOT NULL CHECK(length(amount_mantissa)=16),
    precision INTEGER NOT NULL CHECK(precision BETWEEN 0 AND 28),
    role INTEGER NOT NULL CHECK(role IN (0,1)),
    PRIMARY KEY(journal_key,line_key)
) STRICT, WITHOUT ROWID;
CREATE TABLE posting_daily_totals (
    day_utc INTEGER NOT NULL,
    account_id BLOB NOT NULL CHECK(length(account_id)=16),
    instrument_key INTEGER NOT NULL REFERENCES instruments(instrument_key),
    asset_id BLOB NOT NULL CHECK(length(asset_id)=16),
    side INTEGER NOT NULL CHECK(side IN (0,1)),
    precision INTEGER NOT NULL CHECK(precision BETWEEN 0 AND 28),
    amount_mantissa BLOB NOT NULL CHECK(length(amount_mantissa)=16),
    PRIMARY KEY(day_utc, account_id, instrument_key, asset_id, side, precision)
) STRICT, WITHOUT ROWID;
