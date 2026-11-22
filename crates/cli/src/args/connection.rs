#![doc = r" Arguments of the connection commands."]

use super::{Args, PathBuf, Subcommand};

pub(crate) mod add;
pub(crate) mod authorize;
pub(crate) mod configure;
pub(crate) mod credentials;
pub(crate) mod custom;
pub(crate) mod delete;
pub(crate) mod get;
pub(crate) mod node_help;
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
    #[doc = r" Register a connection, optionally with its settings and credentials, without network access."]
    #[command(
        subcommand,
        after_help = "Examples:\n  clams-cli connection add river --label 'River account'\n  clams-cli connection add xpub --label Savings --config wallet.json\n\nChoose a kind above, then run clams-cli connection add KIND --help for its flags. Run clams-cli config connection add KIND for configuration fields, examples and alternatives. Use plugin list to discover installed connectors. A fresh book needs setup first.\n\nRegistration and any supplied settings and credentials commit together without contacting the provider. Without settings a syncable connection can be configured later with connection configure. The label must be unique. JSON returns schema clams.connection-add.v1 with connection_id, kind, plugin, configured, root_revision, status and next_command. A configured Bitcoin or Liquid wallet also reports its address count or discovery scope and the selected onchain source. Exit 0 means registered, 1 means a settings, credential or book error, and 2 means invalid arguments."
    )]
    Add(add::AddKind),
    #[doc = r" List registered connections by label, including their last stored sync time."]
    #[command(
        long_about = "List active connections in case-sensitive label order, or only deleted connections with --deleted. Connections without a label come first. A deleted connection keeps its ID and kind with state Deleted; its label, settings and archive are gone. The table includes the last stored sync time in UTC, exact Unix seconds outside the calendar range, or Unknown when unavailable. JSON uses schema clams.connection-list.v1 with items and next; pass next to --cursor for another page. Requires an existing book; a missing book fails with exit 1 and is not created."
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
    #[doc = r" List only deleted connections instead of active ones."]
    #[arg(long)]
    pub deleted: bool,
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
