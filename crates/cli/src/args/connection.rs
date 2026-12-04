#![doc = r" Arguments of the connection commands."]

use super::{Args, PathBuf, Subcommand};

pub(crate) mod add;
pub(crate) mod authorize;
pub(crate) mod credentials;
pub(crate) mod custom;
pub(crate) mod delete;
pub(crate) mod get;
pub(crate) mod import;
pub(crate) mod node_help;
pub(crate) mod policy;
pub(crate) mod records;
pub(crate) mod sync;
pub(crate) mod sync_timeout;
pub(crate) mod update;

#[derive(Subcommand)]
pub(crate) enum ConnectionCommand {
    #[doc = "Browse retained source records without contacting a provider."]
    Records(records::RecordsArgs),
    #[doc = "Update a connection's display label, provider settings, or saved credentials offline."]
    Update(update::UpdateArgs),
    #[doc = "Delete a connection and its archive rows, keeping saved event metadata."]
    Delete(delete::DeleteArgs),
    #[doc = r" Register a connection with its settings and credentials without network access."]
    #[command(
        subcommand,
        after_help = "Examples:\n  clams connection add river --label 'River account'\n  clams connection add xpub --label Savings --config wallet.json\n\nChoose a kind above, then run clams connection add KIND --help for its flags. Run clams config connection add KIND for configuration fields, examples and alternatives. Use plugin list to discover installed connectors. A fresh book needs setup first.\n\nRegistration, settings and credentials commit together without contacting the provider. Syncable kinds require settings at registration; only import-only kinds (river, phoenix, custom) take a bare --label. Update settings or credentials later with connection update. The label must be unique. JSON returns schema clams.connection-add.v1 with connection_id, kind, plugin, configured, root_revision, status and next_command."
    )]
    Add(add::AddKind),
    #[doc = r" List registered connections by label, including their last stored sync time."]
    #[command(
        long_about = "List active connections in case-sensitive label order, or only deleted connections with --deleted. Connections without a label come first. A deleted connection keeps its ID and kind with state Deleted; its label, settings and archive are gone. The table includes the last stored sync time in UTC, exact Unix seconds outside the calendar range, or Unknown when unavailable. JSON uses schema clams.connection-list.v1 with items and next; pass next to --cursor for another page. Requires an existing book; a missing book fails with exit 1 and is not created."
    )]
    List(ListArgs),
    #[doc = r" Authorize a plugin connection in your browser and save the credential it issues."]
    Authorize(authorize::AuthorizeArgs),
    #[doc = r" Revoke a plugin connection's saved credential at the server and clear it, keeping its records."]
    Deauthorize(authorize::DeauthorizeArgs),
    #[doc = r" Acquire and retain data from a configured connection."]
    Sync(sync::SyncArgs),
    #[doc = r" Read an exported statement or wallet CSV into a registered connection."]
    Import(import::ImportArgs),
    #[doc = r" Inspect one connection's stored summary without network access."]
    Get(get::GetArgs),
    #[doc = r" Get or replace optional accounting choices for a connection."]
    #[command(
        long_about = "Choose how Clams turns a connection's stored activity into journal entries. A policy supplies optional accounting instructions, such as which income account receives money from an unknown counterparty or how a missing receipt fee is allocated. Most connections can use the defaults. Provider settings are updated with connection update."
    )]
    Policy(policy::PolicyArgs),
}

#[derive(Args)]
pub(crate) struct ListArgs {
    #[doc = r" List only deleted connections instead of active ones."]
    #[arg(long)]
    pub deleted: bool,
    #[doc = r" Maximum rows returned in this page (1-1000)."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = r" Opaque continuation cursor returned by the previous page."]
    #[arg(long)]
    pub cursor: Option<String>,
}
