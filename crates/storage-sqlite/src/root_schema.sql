CREATE TABLE metadata (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version > 0),
    value BLOB NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0)
) STRICT, WITHOUT ROWID;
CREATE TABLE metadata_tags (
    metadata_id TEXT NOT NULL,
    tag TEXT NOT NULL,
    PRIMARY KEY (metadata_id, tag),
    FOREIGN KEY (metadata_id) REFERENCES metadata(id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX metadata_tags_tag ON metadata_tags(tag, metadata_id);

CREATE TABLE event_metadata (
    event_id TEXT PRIMARY KEY,
    revision INTEGER NOT NULL CHECK (revision > 0),
    note TEXT,
    note_search TEXT,
    excluded INTEGER NOT NULL CHECK (excluded IN (0, 1)),
    btc_fiat_rate_mantissa BLOB,
    btc_fiat_rate_precision INTEGER,
    btc_fiat_pair TEXT,
    tax_treatment TEXT,
    carryover_basis_mantissa BLOB,
    carryover_basis_precision INTEGER,
    carryover_pair TEXT,
    carryover_acquired_seconds INTEGER,
    carryover_acquired_nanos INTEGER,
    carryover_loss_basis_mantissa BLOB,
    carryover_loss_basis_precision INTEGER,
    custody_asset_account BLOB,
    custody_liability_account BLOB,
    custody_fee_payer TEXT,
    CHECK ((note IS NULL) = (note_search IS NULL)),
    CHECK (
        (btc_fiat_rate_mantissa IS NULL AND btc_fiat_rate_precision IS NULL AND btc_fiat_pair IS NULL)
        OR
        (length(btc_fiat_rate_mantissa) = 16 AND btc_fiat_rate_precision BETWEEN 0 AND 28 AND btc_fiat_pair IS NOT NULL)
    ),
    CHECK (
        (tax_treatment IS NULL
            AND carryover_basis_mantissa IS NULL AND carryover_basis_precision IS NULL
            AND carryover_pair IS NULL
            AND carryover_acquired_seconds IS NULL AND carryover_acquired_nanos IS NULL
            AND carryover_loss_basis_mantissa IS NULL AND carryover_loss_basis_precision IS NULL)
        OR (tax_treatment IN ('non_realization', 'write_off')
            AND carryover_basis_mantissa IS NULL AND carryover_basis_precision IS NULL
            AND carryover_pair IS NULL
            AND carryover_acquired_seconds IS NULL AND carryover_acquired_nanos IS NULL
            AND carryover_loss_basis_mantissa IS NULL AND carryover_loss_basis_precision IS NULL)
        OR (tax_treatment = 'carryover_basis'
            AND length(carryover_basis_mantissa) = 16 AND carryover_basis_precision BETWEEN 0 AND 28
            AND carryover_pair IS NOT NULL
            AND carryover_acquired_seconds IS NOT NULL
            AND carryover_acquired_nanos BETWEEN 0 AND 999999999
            AND (
                (carryover_loss_basis_mantissa IS NULL AND carryover_loss_basis_precision IS NULL)
                OR (length(carryover_loss_basis_mantissa) = 16 AND carryover_loss_basis_precision BETWEEN 0 AND 28)
            ))
    ),
    CHECK (
        (custody_asset_account IS NULL AND custody_liability_account IS NULL AND custody_fee_payer IS NULL)
        OR
        (length(custody_asset_account) = 16 AND length(custody_liability_account) = 16 AND custody_fee_payer IN ('custodial', 'owner'))
    )
) STRICT, WITHOUT ROWID;
CREATE INDEX event_metadata_excluded ON event_metadata(event_id) WHERE excluded = 1;
CREATE INDEX event_metadata_custody ON event_metadata(event_id) WHERE custody_asset_account IS NOT NULL;
CREATE TABLE event_metadata_tags (
    event_id TEXT NOT NULL,
    tag TEXT NOT NULL,
    PRIMARY KEY (event_id, tag),
    FOREIGN KEY (event_id) REFERENCES event_metadata(event_id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX event_metadata_tags_tag ON event_metadata_tags(tag, event_id);
CREATE TABLE journal_account_adjustments (
    event_id TEXT NOT NULL,
    journal_id TEXT NOT NULL,
    line_id TEXT NOT NULL,
    account_id BLOB NOT NULL CHECK (length(account_id) = 16),
    effective_seconds INTEGER NOT NULL,
    effective_nanos INTEGER NOT NULL CHECK (effective_nanos BETWEEN 0 AND 999999999),
    PRIMARY KEY (event_id, journal_id, line_id),
    FOREIGN KEY (event_id) REFERENCES event_metadata(event_id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
CREATE INDEX journal_account_adjustments_account
    ON journal_account_adjustments(account_id, journal_id, line_id);

CREATE TABLE transfer_links (
    id BLOB PRIMARY KEY CHECK(length(id)=16),
    from_journal TEXT NOT NULL,
    from_line TEXT NOT NULL,
    to_journal TEXT NOT NULL,
    to_line TEXT NOT NULL,
    asserted_seconds INTEGER NOT NULL,
    asserted_nanos INTEGER NOT NULL CHECK(asserted_nanos BETWEEN 0 AND 999999999),
    UNIQUE(from_journal,from_line),
    UNIQUE(to_journal,to_line)
) STRICT, WITHOUT ROWID;

CREATE TABLE lot_designations (
    disposal_lot_id TEXT NOT NULL CHECK(length(disposal_lot_id) > 0),
    leg TEXT NOT NULL CHECK(leg IN ('principal','fee')),
    position INTEGER NOT NULL CHECK(position >= 0),
    acquisition_lot_id TEXT NOT NULL CHECK(length(acquisition_lot_id) > 0),
    quantity_msats INTEGER NOT NULL CHECK(quantity_msats > 0),
    designated_seconds INTEGER NOT NULL,
    designated_nanos INTEGER NOT NULL CHECK(designated_nanos BETWEEN 0 AND 999999999),
    PRIMARY KEY(disposal_lot_id,leg,position),
    UNIQUE(disposal_lot_id,leg,acquisition_lot_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE cutover_allocations (
    effective_seconds INTEGER NOT NULL,
    effective_nanos INTEGER NOT NULL CHECK(effective_nanos BETWEEN 0 AND 999999999),
    custody_id TEXT NOT NULL CHECK(length(custody_id) > 0),
    position INTEGER NOT NULL CHECK(position >= 0),
    acquisition_lot_id TEXT NOT NULL CHECK(length(acquisition_lot_id) > 0),
    quantity_msats INTEGER NOT NULL CHECK(quantity_msats > 0),
    PRIMARY KEY(effective_seconds,effective_nanos,custody_id,position),
    UNIQUE(effective_seconds,effective_nanos,custody_id,acquisition_lot_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE generations (
    generation INTEGER PRIMARY KEY CHECK (generation > 0),
    covered_revision INTEGER NOT NULL CHECK (covered_revision >= 0),
    chart_revision INTEGER NOT NULL CHECK (chart_revision >= 0),
    code_version TEXT NOT NULL CHECK (length(code_version) > 0),
    coverage TEXT NOT NULL CHECK (coverage IN ('complete', 'partial', 'unknown')),
    issue_count INTEGER NOT NULL CHECK (issue_count >= 0),
    journal_count INTEGER NOT NULL CHECK (journal_count >= 0),
    row_count INTEGER NOT NULL CHECK (row_count >= 0)
) STRICT;
CREATE TABLE generation_sources (
    connection_id BLOB PRIMARY KEY CHECK (length(connection_id) = 16),
    data_revision INTEGER NOT NULL CHECK (data_revision >= 0),
    policy_revision INTEGER NOT NULL CHECK (policy_revision >= 0),
    configuration_revision INTEGER NOT NULL CHECK (configuration_revision >= 0),
    active INTEGER NOT NULL CHECK (active IN (0, 1)),
    network TEXT,
    included INTEGER NOT NULL CHECK (included IN (0, 1))
) STRICT, WITHOUT ROWID;

