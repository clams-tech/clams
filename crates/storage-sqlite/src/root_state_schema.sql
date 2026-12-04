PRAGMA application_id = 1129074003;
PRAGMA user_version = 1;
CREATE TABLE root_state (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    root_id BLOB NOT NULL CHECK (length(root_id) = 16),
    format_version INTEGER NOT NULL CHECK (format_version > 0),
    instance_epoch INTEGER NOT NULL CHECK (instance_epoch >= 0),
    data_revision INTEGER NOT NULL CHECK (data_revision >= 0),
    journal_metadata_revision INTEGER NOT NULL CHECK (journal_metadata_revision >= 0),
    chart_revision INTEGER NOT NULL CHECK (chart_revision >= 0),
    reporting_currency BLOB CHECK (reporting_currency IS NULL OR length(reporting_currency) = 16) REFERENCES catalogue_assets(id)
) STRICT;
