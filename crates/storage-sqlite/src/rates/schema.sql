CREATE TABLE exchange_rates(
    pair TEXT NOT NULL CHECK(length(pair) = 7 AND pair GLOB 'BTC-[A-Z][A-Z][A-Z]' AND pair <> 'BTC-BTC'),
    at_seconds INTEGER NOT NULL CHECK(at_seconds >= 0 AND at_seconds % 3600 = 0),
    price TEXT NOT NULL CHECK(length(price) BETWEEN 1 AND 40),
    granularity INTEGER NOT NULL CHECK(granularity IN (1, 2)),
    source INTEGER NOT NULL CHECK(source BETWEEN 1 AND 4),
    PRIMARY KEY(pair, at_seconds)
) STRICT, WITHOUT ROWID;

CREATE TABLE exchange_rate_archives(
    pair TEXT PRIMARY KEY CHECK(length(pair) = 7 AND pair GLOB 'BTC-[A-Z][A-Z][A-Z]' AND pair <> 'BTC-BTC'),
    archive_through INTEGER NOT NULL CHECK(archive_through >= 0 AND archive_through % 3600 = 0)
) STRICT, WITHOUT ROWID;
