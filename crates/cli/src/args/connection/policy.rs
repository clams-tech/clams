#![doc = "Arguments and help for reading or replacing a connection's accounting choices."]

use super::{Args, PathBuf, Subcommand};

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams connection policy get "My wallet"
  clams connection policy set "My wallet" --policy-file policy.json
  clams journals process

Get reads the saved choices. Set replaces them from a JSON file; the next journals process applies the changes. Both commands accept a UUID or case-sensitive exact label. Unknown or ambiguous connections fail without changing the book. Results go to stdout; failures go to stderr with exit 1, or exit 2 for argument errors."#)]
pub(crate) struct PolicyArgs {
    #[command(subcommand)]
    pub command: PolicyCommand,
}

#[derive(Subcommand)]
pub(crate) enum PolicyCommand {
    #[doc = "Read a connection's saved accounting choices and their revision."]
    #[command(
        long_about = "Read the optional accounting instructions saved for a connection. For example, a policy can send receipts from unknown counterparties to a chosen income account. A registered connection with no saved policy uses the defaults and returns revision null and policy null."
    )]
    Get(GetPolicyArgs),
    #[doc = "Replace a connection's accounting choices from a JSON file."]
    #[command(
        long_about = "Replace the accounting instructions used when Clams builds journals for this connection. The input is one JSON object, at most 2 MiB. Omitted sections return to their defaults. A file containing {} clears the accounting choices. A set that changes the saved policy advances its revision; a set identical to the saved policy writes nothing and keeps its revision. The next journals process applies changed choices to stored activity."
    )]
    Set(SetPolicyArgs),
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams connection policy get "My wallet"
  clams connection policy get UUID --json

Reads local data without contacting the provider or changing the book. JSON uses schema clams.connection-policy-get.v1 with connection_id, revision and policy. Use connection policy set to replace the accounting choices."#)]
pub(crate) struct GetPolicyArgs {
    #[doc = "Registered connection UUID or label (case-insensitive when unambiguous)."]
    #[arg(value_name = "CONNECTION")]
    pub connection: String,
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams connection policy set "My wallet" --policy-file policy.json --dry-run --json
  clams connection policy set "My wallet" --policy-file policy.json
  clams journals process

Example policy.json, using an active income account UUID from chart list:
  {"unknown_counterparties":{"receipts":"<income-account-uuid>"}}

Run clams config connection policy set for all field paths, valid enum choices and the full list of Lightning/channel activity names.

Sections:
  unknown_counterparties (all kinds): receipts selects an active income account and sends an active expense account for an unknown counterparty, including channel pushes. An omitted side keeps uncategorized income or expense. Create custom accounts with chart add.
  lightning_profitability (Core Lightning, LND, NWC, Phoenixd): fees maps Lightning or channel activity names to operating, ordinary_payment or out_of_scope. capital selects owned_operating_capital or outside_operating_capital. Omitted choices remain unknown in report lightning-pnl.
  nwc_receipts (NWC): exact gross, net and recipient-fee treatment for an incoming transaction.
  bitcoin (Address, xpub, descriptor): wallet ownership, purposes, spend_sets, channel_coverage_complete, funding and closing facts. allocations maps each transaction id to wallets (connection UUID to received_sats, paid_sats, fee_sats and burn_sats), outside (the same four fields), optional internal transfers (from, to, amount_sats) and optional prevouts (txid:vout to satoshis for unavailable external inputs). Ownership still comes from the ownership assertions; an allocation does not fill missing owned input amounts.
  liquid (Liquid descriptors): pegs binds liquid_txid and endpoint ({"input":0} or {"output":0}) to bitcoin_network and bitcoin_outpoint (txid:vout). Peg legs keep their own dates and use one Liquid-time market price. Optional asset_bindings selecting a registered asset by network, liquid_asset and ledger_asset. Omitted mappings use registered native token references. Outgoing totals are derived automatically.

Sections for another connection kind are rejected. Synced Liquid amounts are retained independently of policy choices. --dry-run validates the file against the connection and reports the current revision and would_change without writing. JSON uses schema clams.connection-policy-set.v1 with the canonical connection_id, revision and status: applied for a changed policy, unchanged with the stored revision when the file repeats the saved policy, or dry_run with dry_run=true and would_change. No provider is contacted."#)]
pub(crate) struct SetPolicyArgs {
    #[doc = "Registered active connection UUID or label (case-insensitive when unambiguous)."]
    #[arg(value_name = "CONNECTION")]
    pub connection: String,
    #[doc = "See clams config connection policy set for fields. JSON file replacing the accounting choices, at most 2 MiB; {} clears them."]
    #[arg(long, value_name = "FILE")]
    pub policy_file: PathBuf,
    #[doc = "Validate the policy file and report whether it would change without writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}
