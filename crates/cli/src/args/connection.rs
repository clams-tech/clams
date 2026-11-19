#![doc = r" Arguments of the connection commands."]

use super::{Args, PathBuf, Subcommand};

pub(crate) mod authorize;
pub(crate) mod configure;
pub(crate) mod credentials;
pub(crate) mod custom;
pub(crate) mod delete;
pub(crate) mod get;
pub(crate) mod phoenix;
pub(crate) mod policy;
pub(crate) mod records;
pub(crate) mod sync;
pub(crate) mod sync_timeout;

#[derive(Subcommand)]
pub(crate) enum ConnectionCommand {
    #[doc = "Browse retained source records without contacting a provider."]
    Records(records::RecordsArgs),
    #[doc = "Update a connection's display label, keeping its provider settings and stored history."]
    Update(UpdateArgs),
    #[doc = "Delete a connection and its archive rows, retaining orphaned user decisions."]
    Delete(delete::DeleteArgs),
    #[doc = "List connection kinds with short descriptions and example configuration JSON."]
    #[command(
        after_help = "Reads local metadata without opening a book or contacting a provider. Output goes to stdout. Installed connector plugins are read from $HOME/.clams/plugins. --json returns {schema: clams.connection-kinds.v1, kinds: [{kind, summary, example_configuration}], plugins: [{plugin, version, origins}]}; example_configuration is null for import-only, nwc and plugin kinds. --plain prints one tab-separated row per kind with compact JSON in the third column. Replace placeholders and example endpoints before using a configuration with connection add --config FILE or connection configure --connection UUID --config FILE. The address, xpub, descriptor and liquid-descriptor examples omit the optional source_id, so configure uses the only onchain source on the connection's chain. Credential files (--rune-file for core-ln, --macaroon-file or --lnc-pairing-file for lnd, --password-file for phoenixd, and optionally --ca-file) are given to connection add or connection configure, and sync uses the saved credentials."
    )]
    Kinds,
    #[doc = r" Register a connection, optionally with its settings and credentials, without network access."]
    Add(AddArgs),
    #[doc = r" List registered connections by label, including their last stored sync time."]
    #[command(
        long_about = "List connections in case-sensitive label order. Connections without a label come first. The table includes the last stored sync time in UTC, exact Unix seconds outside the calendar range, or Unknown when unavailable. JSON uses schema clams.connection-list.v1 with items and next; pass next to --cursor for another page. Requires an existing book; a missing book fails with exit 1 and is not created."
    )]
    List(ListArgs),
    #[doc = r" Save the settings used by a connection's sync workflow."]
    Configure(configure::ConfigureArgs),
    #[doc = r" Authorize a plugin connection in your browser and save the credential it issues."]
    Authorize(authorize::AuthorizeArgs),
    #[doc = r" Revoke a plugin connection's saved credential at the server and clear it, keeping its records."]
    Deauthorize(authorize::DeauthorizeArgs),
    #[doc = r" Acquire and retain data from a configured connection."]
    Sync(sync::SyncArgs),
    #[doc = r" Retain source-native data for a registered connection."]
    Import(ImportArgs),
    #[doc = r" Inspect one connection's stored summary without network access."]
    Get(get::GetArgs),
    #[doc = r" Get or replace optional accounting choices for a connection."]
    #[command(
        long_about = "Choose how Clams turns a connection's stored activity into journal entries. A policy supplies optional accounting instructions, such as which income account receives money from an unknown counterparty or how a missing receipt fee is allocated. Most connections can use the defaults. Provider settings are saved with connection configure."
    )]
    Policy(policy::PolicyArgs),
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams-cli connection add --kind river --label 'River account' --json\n  clams-cli connection add --kind core-ln --label 'My node' --config cln.json --rune-file rune.txt\n  clams-cli connection add --kind nwc --label Alby --pairing-file alby-nwc.txt\n  clams-cli connection add --kind plugin --plugin acme --label 'Acme bank'\n\nRequires an existing book; a missing book fails with exit 1 and is not created. Without --config or --pairing-file the connection is registered unconfigured; configure it with connection configure before it syncs. With --config FILE (--pairing-file FILE for nwc) and the credential files its kind needs, add registers the connection, saves its settings and saves its credentials in one write. Settings are read exactly as connection configure reads them, credentials get the same local checks (see connection configure --help), and no provider is contacted. A rejected setting or credential writes nothing: no connection is created and the label stays free. A flag the kind does not accept is rejected before anything is written; import-only and plugin kinds reject --config, --pairing-file and the credential files, and credential files require --config or --pairing-file. Credentials are excluded from backups unless --include-credentials is selected. A plugin connection names the installed connector plugin it syncs through with --plugin, then is authorized with connection authorize; other kinds reject --plugin. Each connection receives a generated UUID, printed as connection_id. Labels are unique among live connections; a label another connection holds is rejected, naming that connection, and deleting a connection frees its label. JSON uses schema clams.connection-add.v1 with connection_id, kind, plugin (the plugin id, or null for other kinds), configured (whether settings were saved), root_revision and status=applied. Results go to stdout; errors go to stderr. Exit 0 means registered, 1 means an unknown kind, an invalid or taken label, rejected settings or credentials, or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct AddArgs {
    #[doc = r" Stable adapter kind. Run `connection kinds` for accepted values."]
    #[arg(long)]
    pub kind: String,
    #[doc = r" Local display label, unique among live connections."]
    #[arg(long)]
    pub label: String,
    #[doc = r" plugin only: id of the connector plugin the connection syncs through; see plugin list."]
    #[arg(long, value_name = "ID")]
    pub plugin: Option<String>,
    #[doc = r" JSON settings file for the kind, at most 64 KiB, read as connection configure reads it. Not used by nwc."]
    #[arg(long, value_name = "FILE", conflicts_with = "pairing_file")]
    pub config: Option<PathBuf>,
    #[doc = r" nwc only: file holding the wallet's nostr+walletconnect:// pairing string."]
    #[arg(long, value_name = "FILE")]
    pub pairing_file: Option<PathBuf>,
    #[command(flatten)]
    pub credentials: credentials::CredentialArgs,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams-cli connection update --connection 'My wallet' --label 'Savings wallet'\n  clams-cli connection update --connection UUID --label 'Savings wallet' --json\n\nAccepts a UUID or case-sensitive exact label. Changes only the display label; stored provider settings, credentials, history and journal freshness are retained. Repeating the same label writes nothing; a label another live connection holds is rejected, naming that connection. No provider is contacted. JSON uses schema clams.connection-update.v1 with connection_id, label and status: applied for a new label, unchanged for the current one. Results go to stdout and errors to stderr. Exit 0 means updated or already labelled, 1 means an invalid or taken label, unknown or inactive connection, ambiguous selector or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct UpdateArgs {
    #[doc = "Registered active connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = "New nonempty display label, at most 512 bytes, without control characters, unique among live connections."]
    #[arg(long)]
    pub label: String,
}

#[derive(Args)]
pub(crate) struct ListArgs {
    #[doc = r" Maximum rows returned in this page (1-1000)."]
    #[arg(long, default_value_t = 100)]
    pub limit: u32,
    #[doc = r" JSON continuation returned by the previous page."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(
    after_help = "Each import prints a receipt with source, history_coverage, archive_id, imported, revision, imported_at_millis, event_ids, review_rows and outcomes. --json prints it as JSON with schema clams.connection-import.v1 and --plain as key/value lines (event_ids.0). Repeating an imported file changes nothing and reports imported=false."
)]
pub(crate) struct ImportArgs {
    #[command(subcommand)]
    pub command: ImportCommand,
}

#[derive(Subcommand)]
pub(crate) enum ImportCommand {
    #[doc = r" Retain a mapped Custom CSV and its explicit accounting context."]
    Custom(custom::CustomImportArgs),
    #[doc = r" Retain a River Account Activity CSV and its explicit accounting context."]
    River(RiverImportArgs),
    #[doc = r" Retain a Phoenix payment-history CSV and its explicit accounting context."]
    Phoenix(phoenix::PhoenixImportArgs),
    #[doc = r" Retain a Phoenixd server-exported payment-history CSV and its explicit context."]
    Phoenixd(phoenix::PhoenixImportArgs),
}

#[derive(Args)]
#[command(
    after_help = "Uses the automatically registered BTC asset and Bitcoin mainnet. Supported activity is accounted for during journals process; malformed or unsupported rows remain for review."
)]
pub(crate) struct RiverImportArgs {
    #[doc = r" Registered River connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = r" River Account Activity CSV. Exact original bytes are retained."]
    #[arg(long)]
    pub input: PathBuf,
    #[doc = r" Optional USD asset UUID, denominated in USD at precision 2; without it every trade is retained for review."]
    #[arg(long, value_name = "UUID")]
    pub usd_asset: Option<String>,
    #[doc = r" Explicit source correction in `EVENT_ID=REVISION` form; repeat as needed."]
    #[arg(long = "correction", value_name = "EVENT_ID=REVISION")]
    pub corrections: Vec<String>,
}
