CREATE TABLE journals (
    journal_key INTEGER PRIMARY KEY,
    journal_id TEXT NOT NULL,
    canonical_entity_override TEXT,
    canonical_kind TEXT NOT NULL,
    timestamp_seconds INTEGER NOT NULL,
    timestamp_nanos INTEGER NOT NULL CHECK(timestamp_nanos BETWEEN 0 AND 999999999),
    kind TEXT NOT NULL,
    encoded_bytes INTEGER NOT NULL CHECK(encoded_bytes>0),
    row_count INTEGER NOT NULL CHECK(row_count>0),
    unit_kind INTEGER NOT NULL,
    unit_key_override BLOB,
    link_key BLOB,
    canonical_entity_id TEXT AS (COALESCE(canonical_entity_override, CASE canonical_kind WHEN 'onchain-transaction' THEN 'ce:v1:' || substr(journal_id, 9, length(journal_id) - 73) || ':onchain-transaction:' || substr(journal_id, -64) WHEN 'liquid-transaction' THEN journal_id END)) VIRTUAL,
    unit_key BLOB AS (COALESCE(unit_key_override, CAST(substr(journal_id, -64) AS BLOB))) VIRTUAL
);
CREATE TABLE issues (
    issue_key TEXT PRIMARY KEY,
    event_id TEXT,
    code INTEGER NOT NULL,
    unit_kind INTEGER NOT NULL,
    unit_key BLOB NOT NULL,
    connection_id BLOB,
    journal_id TEXT,
    detail BLOB NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX issues_by_event ON issues(event_id) WHERE event_id IS NOT NULL;
CREATE INDEX issues_by_unit ON issues(unit_kind, unit_key);
CREATE INDEX issues_by_key_length ON issues(length(CAST(issue_key AS BLOB)), issue_key);
CREATE TABLE posting_lines (
    line_key INTEGER PRIMARY KEY,
    line_id TEXT NOT NULL UNIQUE
) STRICT;
CREATE TABLE postings (
    journal_key INTEGER NOT NULL,
    line_key INTEGER NOT NULL REFERENCES posting_lines(line_key),
    account_id BLOB NOT NULL CHECK(length(account_id)=16),
    instrument_key INTEGER NOT NULL REFERENCES instruments(instrument_key),
    asset_id BLOB NOT NULL CHECK(length(asset_id)=16),
    side INTEGER NOT NULL CHECK(side IN (0,1)),
    amount_mantissa BLOB NOT NULL CHECK(length(amount_mantissa)=16),
    precision INTEGER NOT NULL CHECK(precision BETWEEN 0 AND 28),
    role INTEGER NOT NULL CHECK(role IN (0,1)),
    PRIMARY KEY(journal_key,line_key)
) WITHOUT ROWID;
