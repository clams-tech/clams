CREATE INDEX journals_event ON journals(canonical_entity_id);
CREATE INDEX journals_chronology
    ON journals(timestamp_seconds,timestamp_nanos,kind,journal_id);
CREATE INDEX journals_kind_chronology
    ON journals(kind,timestamp_seconds,timestamp_nanos,journal_id);
CREATE INDEX postings_account ON postings(account_id,journal_key);
CREATE INDEX postings_instrument ON postings(instrument_key,journal_key);
CREATE INDEX postings_journal_instrument ON postings(journal_key,instrument_key);
CREATE INDEX postings_asset ON postings(asset_id,journal_key);
CREATE INDEX journals_by_unit ON journals(unit_kind,unit_key);
CREATE INDEX journals_by_link_key ON journals(link_key) WHERE link_key IS NOT NULL;
CREATE UNIQUE INDEX journals_id ON journals(journal_id);
