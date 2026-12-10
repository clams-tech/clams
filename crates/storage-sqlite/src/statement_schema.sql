CREATE TABLE statement_files(
    id TEXT PRIMARY KEY,
    wallet_id BLOB NOT NULL CHECK(length(wallet_id)=16) REFERENCES connections(id),
    source TEXT NOT NULL,
    policy_binding TEXT NOT NULL,
    imported_at_ms INTEGER NOT NULL CHECK(imported_at_ms>=0),
    revision INTEGER NOT NULL CHECK(revision>0),
    file BLOB NOT NULL
) STRICT;
CREATE INDEX statement_files_wallet ON statement_files(wallet_id);

CREATE TABLE statement_rows(
    file_id TEXT NOT NULL REFERENCES statement_files(id),
    row_number INTEGER NOT NULL CHECK(row_number>0),
    ambiguous INTEGER NOT NULL CHECK(ambiguous IN (0,1)),
    record BLOB NOT NULL,
    PRIMARY KEY(file_id,row_number)
) STRICT;

CREATE TABLE statement_events(
    id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision>0),
    archive_id TEXT NOT NULL REFERENCES statement_files(id),
    record BLOB NOT NULL CHECK(length(record)<=4194304),
    PRIMARY KEY(id,revision)
) STRICT;
CREATE INDEX statement_events_revision ON statement_events(revision);
CREATE INDEX statement_events_archive ON statement_events(archive_id);

CREATE TABLE statement_heads(
    id TEXT PRIMARY KEY,
    revision INTEGER NOT NULL,
    FOREIGN KEY(id,revision) REFERENCES statement_events(id,revision)
) STRICT;
