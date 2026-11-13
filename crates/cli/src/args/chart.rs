#![doc = "Arguments for chart account reads and edits."]

use clams_storage_sqlite::api::catalogue::NormalBalance;

use super::{Args, Subcommand, ValueEnum, removal};

#[derive(Args)]
pub(crate) struct ChartArgs {
    #[command(subcommand)]
    pub command: ChartCommand,
}

#[derive(Subcommand)]
pub(crate) enum ChartCommand {
    #[doc = "List, inspect and edit chart accounts. New books receive the standard chart automatically."]
    Account(AccountArgs),
}

#[derive(Args)]
pub(crate) struct AccountArgs {
    #[command(subcommand)]
    pub command: AccountCommand,
}

#[derive(Subcommand)]
pub(crate) enum AccountCommand {
    #[doc = "List account keys, hierarchy-indented labels, kinds, parents and UUIDs in display order, using a native JSON continuation cursor."]
    List(ListAccountsArgs),
    #[doc = "Get an account by UUID or case-sensitive exact label. Ambiguous labels are rejected."]
    Get(GetAccountArgs),
    #[doc = "Add a custom account beneath a required parent; journals then need reprocessing."]
    Add(AddAccountArgs),
    #[doc = "Update an account's label or description without reprocessing journals. Its parent cannot change."]
    Update(UpdateAccountArgs),
    #[doc = "Retire a custom subaccount, keeping its identity and postings; journals then need reprocessing."]
    Retire(RetireAccountArgs),
    #[doc = "Unretire a retired custom subaccount under its live parent; journals then need reprocessing."]
    Unretire(UnretireAccountArgs),
}

#[derive(Args)]
pub(crate) struct ListAccountsArgs {
    #[doc = "Maximum accounts returned in this page."]
    #[arg(long, default_value_t = 100)]
    pub limit: u32,
    #[doc = "JSON cursor returned as next by the previous list invocation."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
pub(crate) struct GetAccountArgs {
    #[doc = "Account UUID or case-sensitive exact label, such as \"Assets\"."]
    #[arg(long, value_name = "ACCOUNT")]
    pub account: String,
}

#[doc = "Normal balance side chosen on the command line."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum BalanceArg {
    Debit,
    Credit,
}

impl From<BalanceArg> for NormalBalance {
    fn from(value: BalanceArg) -> Self {
        match value {
            BalanceArg::Debit => Self::Debit,
            BalanceArg::Credit => Self::Credit,
        }
    }
}

#[derive(Args)]
pub(crate) struct AddAccountArgs {
    #[doc = "Unique machine-readable key; it cannot be edited later."]
    #[arg(long)]
    pub key: String,
    #[doc = "Display label, unique among siblings."]
    #[arg(long)]
    pub label: String,
    #[doc = "Optional description of the account's purpose."]
    #[arg(long)]
    pub description: Option<String>,
    #[doc = "Parent UUID or case-sensitive exact label. The child inherits its classification and cannot move later."]
    #[arg(long, value_name = "ACCOUNT")]
    pub parent: String,
    #[doc = "Contra side; omitted means the conventional side for the parent's classification."]
    #[arg(long, value_enum)]
    pub normal_balance: Option<BalanceArg>,
    #[doc = "Sibling display order."]
    #[arg(long, default_value_t = 0)]
    pub order: i64,
    #[doc = "Validate the edit and write nothing."]
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("account_edits").required(true).multiple(true).args([
    "label", "description", "clear_description"
])))]
#[command(after_help = removal::help(
    "Examples:\n  clams-cli chart account update --account \"Assets\" --label \"Holdings\"\n  clams-cli chart account update --account \"Assets\" --clear-description --yes --json\n\nOmitted fields retain their values. Setting a label or description overwrites it without confirmation; --clear-description removes the description, so it is a removal."
))]
pub(crate) struct UpdateAccountArgs {
    #[doc = "Account UUID or case-sensitive exact label."]
    #[arg(long, value_name = "ACCOUNT")]
    pub account: String,
    #[doc = "New display label, unique among siblings."]
    #[arg(long)]
    pub label: Option<String>,
    #[doc = "Replace the description. Omitted fields retain their values."]
    #[arg(long, conflicts_with = "clear_description")]
    pub description: Option<String>,
    #[doc = "Remove the description."]
    #[arg(long)]
    pub clear_description: bool,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
pub(crate) struct RetireAccountArgs {
    #[doc = "Custom subaccount UUID or case-sensitive exact label. Root and system accounts cannot retire."]
    #[arg(long, value_name = "ACCOUNT")]
    pub account: String,
    #[doc = "Move child accounts to the retired account's parent instead of refusing."]
    #[arg(long)]
    pub reparent_children: bool,
    #[doc = "Validate the edit and write nothing."]
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams-cli chart account unretire --account UUID --dry-run --json\n  clams-cli chart account unretire --account \"Trips\" --json\n\nReverses chart account retire: the account returns to the live chart with its identity, key, label, description, kind and parent; journals then need reprocessing. It is rejected if the account is not retired, is not a custom subaccount, or its parent is retired (unretire the parent first). Children that retire --reparent-children moved to the parent stay there; unretire does not move them back.\n\nJSON uses schema clams.chart-account-unretire.v1 with account_id, key, label, description, revision, journals_need_reprocessing, root_revision and status=applied; --dry-run validates the edit, writes nothing and returns status=dry_run, dry_run=true and would_change=true. Results go to stdout; errors go to stderr. Exit 0 means unretired or previewed, 1 means a rejected or unknown account or storage failure, and 2 means invalid arguments."
)]
pub(crate) struct UnretireAccountArgs {
    #[doc = "Retired custom subaccount UUID, which retire prints, or its case-sensitive exact label."]
    #[arg(long, value_name = "ACCOUNT")]
    pub account: String,
    #[doc = "Validate the edit and write nothing."]
    #[arg(long)]
    pub dry_run: bool,
}
