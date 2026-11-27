#![doc = "Arguments for saving, listing and removing lot designations used by specific identification."]

pub(crate) mod cutover;

use clap::ValueEnum;

use super::{Args, Subcommand, removal};

#[derive(Args)]
pub(crate) struct DesignationArgs {
    #[command(subcommand)]
    pub command: DesignationCommand,
}

#[derive(Subcommand)]
pub(crate) enum DesignationCommand {
    #[doc = "Save the acquisition lots one disposal leg consumes, replacing any saved for that leg."]
    Set(SetDesignationArgs),
    #[doc = "List every saved lot designation."]
    #[command(after_help = r#"Examples:
  clams designation list
  clams designation list --json

Lists saved designations by disposal lot ID and leg, each with its acquisition lots in consumption order, satoshis, timestamp and attachment status (active, orphaned when a referenced journal is missing from the published generation, or unchecked before journals are published). JSON uses schema clams.designation-list.v1 with designations[].disposal_lot_id, leg, designated_at (RFC 3339), lots[], status, missing_disposal and missing_acquisitions.

Requires an existing book and writes nothing. Results go to stdout and errors to stderr. Exit 0 includes an empty list, exit 1 means a missing book or storage failure, and exit 2 means invalid flags."#)]
    List(ListDesignationArgs),
    #[doc = "Delete the saved designation of one disposal leg."]
    Delete(RemoveDesignationArgs),
    #[doc = "Save, list or delete the lots each custody receives when gains policies change from pool to custody scope."]
    Cutover(cutover::CutoverArgs),
}

#[doc = r" Principal or fee leg of a disposal."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum LegArg {
    #[doc = r" Bitcoin sent or paid out."]
    Principal,
    #[doc = r" Fee bitcoin of the same event."]
    Fee,
}

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams designation set 'JOURNAL 0002' --lot 'JOURNAL 0001'=150000
  clams designation set 'JOURNAL 0004' --lot A=100000 --lot B=50000.5 --dry-run --json

Lot IDs are the disposal_lot_id and acquisition_lot_id values of report realized-gains rows. The designation records the current time as designated_at; setting it again, even with the same lots, records the new time. Realized-gains rows matched by a designation carry that designated_at. Each --lot names one acquisition lot and the satoshis, with up to three decimals, the disposal takes from it; lots are consumed in the order given and each lot appears once. The quantities must add up to the leg's whole disposal.

Designations apply only to report realized-gains --method specific-identification, where disposals without one use --undesignated. A report checks each designation when it reaches the disposal: a lot that is not open, is held by another custody under --scope custody, holds fewer satoshis than designated, or quantities that do not add up to the disposal stop the report with an error naming the designation. It is never replaced by another choice; correct it with designation set or remove it with designation remove. Designations are stored in the book, so backups include them.

JSON uses schema clams.designation-set.v1 with status (applied or dry_run), designation and replaced, the designation it replaced or null; each designation includes designated_at. --dry-run validates and reports the same result with dry_run=true and would_change, and writes nothing.

Requires an existing book. Results go to stdout and errors to stderr. Exit 0 means saved or previewed; exit 1 means invalid values or storage failure; exit 2 means invalid flags."#)]
pub(crate) struct SetDesignationArgs {
    #[doc = "Disposal lot ID from a realized-gains row."]
    #[arg(value_name = "DISPOSAL_LOT_ID")]
    pub disposal_lot_id: String,
    #[doc = "Disposal leg the designation covers."]
    #[arg(long, value_enum, default_value = "principal")]
    pub leg: LegArg,
    #[doc = "Acquisition lot ID and the satoshis taken from it; repeat in consumption order."]
    #[arg(long = "lot", value_name = "ACQUISITION_LOT_ID=SATS", required = true)]
    pub lots: Vec<String>,
    #[doc = "Validate the designation and report it without writing."]
    #[arg(short = 'n', long)]
    pub dry_run: bool,
}

#[derive(Args)]
pub(crate) struct ListDesignationArgs {}

#[derive(Args)]
#[command(after_help = removal::help(r#"Examples:
  clams designation delete 'JOURNAL 0002' --dry-run
  clams designation delete 'JOURNAL 0002' --leg fee --yes --json

Deletes one leg's saved designation; specific identification then uses --undesignated for that disposal. Deleting a designation that is not saved writes nothing. JSON uses schema clams.designation-delete.v1 with status (applied, unchanged or dry_run), disposal_lot_id, leg and removed, the removed designation or null.

Requires an existing book. Results go to stdout; prompts and errors go to stderr. Exit 0 means deleted, unchanged or previewed; exit 1 means declined confirmation or storage failure; exit 2 means invalid flags."#))]
pub(crate) struct RemoveDesignationArgs {
    #[doc = "Disposal lot ID whose designation is removed."]
    #[arg(value_name = "DISPOSAL_LOT_ID")]
    pub disposal_lot_id: String,
    #[doc = "Disposal leg whose designation is removed."]
    #[arg(long, value_enum, default_value = "principal")]
    pub leg: LegArg,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
