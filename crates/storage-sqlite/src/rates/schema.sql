CREATE TABLE exchange_rates(
    pair TEXT NOT NULL CHECK(length(pair) BETWEEN 3 AND 32),
    at_seconds INTEGER NOT NULL CHECK(at_seconds >= 0 AND at_seconds % 3600 = 0),
    price TEXT NOT NULL CHECK(length(price) BETWEEN 1 AND 40),
    granularity INTEGER NOT NULL CHECK(granularity IN (1, 2)),
    source TEXT NOT NULL CHECK(length(source) BETWEEN 1 AND 64),
    PRIMARY KEY(pair, at_seconds)
) STRICT, WITHOUT ROWID;

CREATE TABLE exchange_rate_archives(
    pair TEXT PRIMARY KEY CHECK(length(pair) BETWEEN 3 AND 32),
    archive_through INTEGER NOT NULL CHECK(archive_through >= 0 AND archive_through % 3600 = 0),
    etag TEXT CHECK(etag IS NULL OR length(etag) BETWEEN 1 AND 512)
) STRICT, WITHOUT ROWID;
