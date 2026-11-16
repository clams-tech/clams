#![doc = "Arguments for saving, listing and removing the lots a custody receives when gains policies change from pool to custody scope."]

use super::super::{Args, Subcommand, removal};

#[derive(Args)]
pub(crate) struct CutoverArgs {
    #[command(subcommand)]
    pub command: CutoverCommand,
}

#[derive(Subcommand)]
pub(crate) enum CutoverCommand {
    #[doc = "Save the acquisition lots one custody receives at a policy change from pool to custody scope, replacing any saved for it."]
    Set(SetCutoverArgs),
    #[doc = "List every saved cutover allocation."]
    #[command(after_help = r#"Examples:
  clams-cli designation cutover list
  clams-cli designation cutover list --json

Lists saved allocations by policy change instant and custody, each with its acquisition lots in application order and their satoshis. JSON uses schema clams.designation-cutover-list.v1 with allocations[].effective_from (RFC 3339), custody_id and lots[].acquisition_lot_id and lots[].quantity_sats.

Requires an existing book and writes nothing. Results go to stdout and errors to stderr. Exit 0 includes an empty list, exit 1 means a missing book or storage failure, and exit 2 means invalid flags."#)]
    List(ListCutoverArgs),
    #[doc = "Remove the saved allocation of one custody at one policy change."]
    Remove(RemoveCutoverArgs),
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams-cli designation cutover set --effective-from 2025-01-01T00:00:00Z --custody 'CONNECTION_ID:ACCOUNT_ID' --lot 'JOURNAL 0001'=150000
  clams-cli designation cutover set --effective-from 2025-01-01T00:00:00Z --custody 'CONNECTION_ID:ACCOUNT_ID' --lot A=100000 --lot B=50000.5 --dry-run --json

When a saved gains policy changes from --scope pool to --scope custody (settings set --gains-method METHOD --scope custody --effective-from INSTANT), the open lots are allocated to the custodies holding bitcoin at that instant. Saved allocations are applied first, each custody's lots in the order given; the rest fill each custody up to its balance, the custody holding the oldest units first. --effective-from must be the instant of such a saved change. --custody is the custody_id of report holdings: an owned account of a registered connection, as CONNECTION_ID:ACCOUNT_ID. Each --lot names one acquisition lot, the acquisition_lot_id of report holdings or realized-gains rows, and the satoshis, with up to three decimals, the custody receives from it; each lot appears once.

A report checks each allocation at the change: a lot that is not open there, or that has fewer satoshis left, or a custody that holds less than allocated, applies what fits and raises a needs-review issue naming the change, so the report is incomplete; an allocation whose policy change was later replaced or removed is not applied and raises the same issue. Allocations are stored in the book, so backups include them.

JSON uses schema clams.designation-cutover-set.v1 with status (applied, unchanged or dry_run), allocation and replaced, the allocation it replaced or null. --dry-run validates and reports the same result with dry_run=true and would_change, and writes nothing.

Requires an existing book. Results go to stdout and errors to stderr. Exit 0 means saved, unchanged or previewed; exit 1 means an unknown custody, no saved change from pool to custody scope at --effective-from, invalid lots or storage failure, with nothing changed; exit 2 means invalid flags."#)]
pub(crate) struct SetCutoverArgs {
    #[doc = "RFC 3339 instant of the saved gains policy change from pool to custody scope."]
    #[arg(long, value_name = "RFC3339")]
    pub effective_from: String,
    #[doc = "Custody ID from report holdings that receives the lots."]
    #[arg(long, value_name = "CUSTODY_ID")]
    pub custody: String,
    #[doc = "Acquisition lot ID and the satoshis the custody receives from it; repeat in application order."]
    #[arg(long = "lot", value_name = "ACQUISITION_LOT_ID=SATS", required = true)]
    pub lots: Vec<String>,
    #[doc = "Validate the allocation and report it without writing."]
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args)]
pub(crate) struct ListCutoverArgs {}

#[derive(Args)]
#[command(after_help = removal::help(r#"Examples:
  clams-cli designation cutover remove --effective-from 2025-01-01T00:00:00Z --custody 'CONNECTION_ID:ACCOUNT_ID' --dry-run
  clams-cli designation cutover remove --effective-from 2025-01-01T00:00:00Z --custody 'CONNECTION_ID:ACCOUNT_ID' --yes --json

Removes one custody's saved allocation at one policy change; reports then fill that custody by the earliest held units. Removing an allocation that is not saved writes nothing. JSON uses schema clams.designation-cutover-remove.v1 with status (applied, unchanged or dry_run), effective_from, custody_id and removed, the removed allocation or null.

Requires an existing book. Results go to stdout; prompts and errors go to stderr. Exit 0 means removed, unchanged or previewed; exit 1 means declined confirmation, an invalid instant or storage failure; exit 2 means invalid flags."#))]
pub(crate) struct RemoveCutoverArgs {
    #[doc = "RFC 3339 instant of the policy change whose allocation is removed."]
    #[arg(long, value_name = "RFC3339")]
    pub effective_from: String,
    #[doc = "Custody ID whose allocation is removed."]
    #[arg(long, value_name = "CUSTODY_ID")]
    pub custody: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
