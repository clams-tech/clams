#![doc = "Arguments for decisions on one source event: tags, notes, exclusion and a manual rate."]

use super::{Args, Subcommand, removal};

#[derive(Args)]
pub(crate) struct EventArgs {
    #[command(subcommand)]
    pub command: EventCommand,
}

#[derive(Subcommand)]
pub(crate) enum EventCommand {
    #[doc = "Add or remove one tag on a source event and all its journals."]
    Tag(EventTagArgs),
    #[doc = "Set or delete the note on a source event and all its journals."]
    Note(EventNoteArgs),
    #[doc = "Exclude every journal from this source event from reports, retaining the original postings."]
    #[command(after_help = DECISION_HELP)]
    Exclude(EventTargetArgs),
    #[doc = "Include every journal from a previously excluded source event in reports."]
    #[command(after_help = DECISION_HELP)]
    Include(EventTargetArgs),
    #[doc = "Set or clear a manual BTC-fiat rate for a source event."]
    Rate(EventRateArgs),
    #[doc = "Set or clear a tax treatment override (non-realization, write-off, or carryover basis) for a source event."]
    Treatment(EventTreatmentArgs),
}

const DECISION_HELP: &str = "Examples:\n  clams-cli event exclude --event-id '<EVENT_ID>' --dry-run --json\n  clams-cli event include --event-id '<EVENT_ID>' --json\n\nCopy event_id from journals list or journals get. Exclusion belongs to the retained source event and applies to every journal it produces. Postings remain available in journals get; reports omit excluded events. These edits do not require journal processing and never alter original postings.\n\nJSON returns the event metadata with status (applied or unchanged) under schema clams.event-exclude.v1 or clams.event-include.v1. --dry-run returns the proposed metadata with status=dry_run, dry_run=true and would_change, without writing. Repeated edits report unchanged and do not advance revisions. Results go to stdout; errors go to stderr. Exit 0 means the decision was applied, unchanged or previewed; 1 means invalid values, an unknown event or a storage failure; 2 means invalid arguments.";

const EVENT_ID_HELP: &str =
    "Source event ID from journals list or journals get; removals also accept stored orphan IDs.";

#[derive(Args)]
pub(crate) struct EventTargetArgs {
    #[arg(long, value_name = "EVENT_ID", help = EVENT_ID_HELP)]
    pub event_id: String,
    #[doc = "Validate the edit and print the proposed metadata without writing."]
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args)]
pub(crate) struct EventRemovalArgs {
    #[arg(long, value_name = "EVENT_ID", help = EVENT_ID_HELP)]
    pub event_id: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}

#[derive(Args)]
pub(crate) struct EventTagArgs {
    #[command(subcommand)]
    pub command: EventTagCommand,
}

#[derive(Subcommand)]
pub(crate) enum EventTagCommand {
    #[doc = "Attach a normalized text tag to a retained source event and all its journals."]
    #[command(after_help = TAG_HELP)]
    Add(TagEditArgs),
    #[doc = "Remove a tag membership from one source event, including a stored orphan."]
    #[command(after_help = removal::help(TAG_HELP))]
    Remove(TagRemoveArgs),
}

const TAG_HELP: &str = r"Examples:
  clams-cli event tag add --event-id '<EVENT_ID>' --tag tax
  clams-cli event tag remove --event-id '<EVENT_ID>' --tag tax --yes --json

Copy event_id from journals list, journals get or journals issues get. One membership applies to every journal from that event and survives journal rebuilds. Tags are trimmed and lowercased, so ' Tax ' and 'tax' identify the same tag. A tag is nonempty, at most 256 UTF-8 bytes, and contains no control characters or comma. An event accepts up to 256 tags.

Add requires a retained event with a stable source identity. Remove also accepts existing stored orphan records; a wholly unknown event ID fails. Repeating an add, or removing an absent tag from a known event, is unchanged. Tag removal affects one event membership; tag rename and tag delete edit every event.

JSON uses schema clams.event-tag-add.v1 or clams.event-tag-remove.v1 with status (applied or unchanged), event_id, revision, tags and note. --dry-run performs the same validation, returns the proposed record with status=dry_run, dry_run=true and would_change, and writes nothing.

Requires an existing book. Results go to stdout and errors to stderr. Exit 0 means success, including unchanged edits; exit 1 means invalid text, unknown event or storage failure; exit 2 means invalid flags.";

const TAG_TEXT_HELP: &str = "Tag text, trimmed and lowercased; no comma or control characters.";

#[derive(Args)]
pub(crate) struct TagEditArgs {
    #[command(flatten)]
    pub target: EventTargetArgs,
    #[arg(long, help = TAG_TEXT_HELP)]
    pub tag: String,
}

#[derive(Args)]
pub(crate) struct TagRemoveArgs {
    #[command(flatten)]
    pub target: EventRemovalArgs,
    #[arg(long, help = TAG_TEXT_HELP)]
    pub tag: String,
}

#[derive(Args)]
pub(crate) struct EventNoteArgs {
    #[command(subcommand)]
    pub command: EventNoteCommand,
}

#[derive(Subcommand)]
pub(crate) enum EventNoteCommand {
    #[doc = "Set or replace the note on a retained source event and all its journals."]
    #[command(after_help = "Examples:
  clams-cli event note set --event-id '<EVENT_ID>' --text 'Paid invoice 42'
  clams-cli event note set --event-id '<EVENT_ID>' --text 'Proposed note' --dry-run --json

Copy event_id from journals list, journals get or journals issues get. Notes follow the source event through journal rebuilds and apply to every journal it produces. JSON uses schema clams.event-note-set.v1 with status (applied or unchanged), event_id, revision, tags and note. --dry-run validates the same edit, returns the proposed record with status=dry_run, dry_run=true and would_change, and writes nothing.")]
    Set(SetNoteArgs),
    #[doc = "Delete the note from a source event."]
    #[command(after_help = removal::help("Examples:
  clams-cli event note delete --event-id '<EVENT_ID>' --dry-run --json
  clams-cli event note delete --event-id '<EVENT_ID>' --yes --json

Removes the event note from every journal it produces. Stored orphaned notes can also be removed. JSON uses schema clams.event-note-delete.v1 with status (applied or unchanged), event_id, revision, tags and note. --dry-run returns the proposed record with status=dry_run, dry_run=true and would_change, and writes nothing."))]
    Delete(EventRemovalArgs),
}

#[derive(Args)]
pub(crate) struct SetNoteArgs {
    #[command(flatten)]
    pub target: EventTargetArgs,
    #[doc = "Single-line note text."]
    #[arg(long)]
    pub text: String,
}

#[derive(Args)]
pub(crate) struct EventRateArgs {
    #[command(subcommand)]
    pub command: EventRateCommand,
}

#[derive(Subcommand)]
pub(crate) enum EventRateCommand {
    #[doc = "Set a positive exact fiat price per BTC for this event's lot basis and proceeds."]
    #[command(
        after_help = "Example:\n  clams-cli event rate set --event-id '<EVENT_ID>' --fiat USD --rate 65000.25 --dry-run --json\n\nCopy event_id from journals list or journals get. The rate applies only to lot reports using the matching BTC-fiat pair. It takes precedence over recorded trade values and cached rates for acquisition basis and principal disposal proceeds; it does not change journal postings, native-unit balances or the holdings market price. Bitcoin fee disposals and other reporting currencies retain their existing valuation. Inspect the saved override with journals get; JSON metadata reports btc_fiat_override. JSON uses schema clams.event-rate-set.v1. --dry-run returns status=dry_run, dry_run=true and would_change, and writes nothing. Results go to stdout and errors to stderr; exits are 0 for success, 1 for rejected values or storage errors, and 2 for invalid arguments."
    )]
    Set(SetRateArgs),
    #[doc = "Clear a source event's manual rate and restore recorded or cached lot valuation."]
    #[command(
        after_help = removal::help("Examples:\n  clams-cli event rate clear --event-id '<EVENT_ID>' --dry-run --json\n  clams-cli event rate clear --event-id '<EVENT_ID>' --yes --json\n\nJSON uses schema clams.event-rate-clear.v1 with status (applied or unchanged) and the event metadata. --dry-run returns status=dry_run, dry_run=true and would_change, and writes nothing. Results go to stdout; prompts and errors go to stderr; exits are 0 for success, 1 for rejected values, declined confirmation or storage errors, and 2 for invalid arguments.")
    )]
    Clear(EventRemovalArgs),
}

#[derive(Args)]
pub(crate) struct SetRateArgs {
    #[command(flatten)]
    pub target: EventTargetArgs,
    #[doc = "Quote currency as three uppercase ASCII letters other than BTC."]
    #[arg(long, value_name = "CODE")]
    pub fiat: String,
    #[doc = "Positive plain decimal fiat units per BTC; no exponent or binary floating point."]
    #[arg(long, value_name = "PRICE")]
    pub rate: String,
}

#[derive(Args)]
pub(crate) struct EventTreatmentArgs {
    #[command(subcommand)]
    pub command: EventTreatmentCommand,
}

#[derive(Subcommand)]
pub(crate) enum EventTreatmentCommand {
    #[doc = "Set a tax treatment override on a retained source event."]
    #[command(
        after_help = "Examples:\n  clams-cli event treatment set --event-id '<EVENT_ID>' --kind non-realization\n  clams-cli event treatment set --event-id '<EVENT_ID>' --kind write-off\n  clams-cli event treatment set --event-id '<EVENT_ID>' --kind carryover-basis --basis 12000.00 --fiat USD --acquired-at 2023-01-15T00:00:00Z --loss-basis 9500.00\n\nCopy event_id from journals list or journals get. non-realization removes disposed inventory with zero realized gain (gifts out, charitable donations). write-off settles disposals at zero proceeds, realizing a loss equal to basis (lost keys, worthless holdings). carryover-basis assigns donor/transferor total cost basis, holding-period start timestamp and optional FMV loss-basis floor (IRC s.1015) to acquisitions in the matching BTC-fiat currency. JSON uses schema clams.event-treatment-set.v1."
    )]
    Set(SetTreatmentArgs),
    #[doc = "Clear a source event's tax treatment override."]
    #[command(
        after_help = removal::help("Examples:\n  clams-cli event treatment clear --event-id '<EVENT_ID>' --dry-run --json\n  clams-cli event treatment clear --event-id '<EVENT_ID>' --yes --json\n\nJSON uses schema clams.event-treatment-clear.v1.")
    )]
    Clear(EventRemovalArgs),
}

#[doc = "Kind of user-declared tax treatment."]
#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum TreatmentKindArg {
    #[doc = "Disposal removes inventory with zero realized gain or loss."]
    NonRealization,
    #[doc = "Disposal settles at zero proceeds, realizing a loss equal to basis."]
    WriteOff,
    #[doc = "Acquisition carries a donor/transferor basis and holding-period start date."]
    CarryoverBasis,
}

#[derive(Args)]
pub(crate) struct SetTreatmentArgs {
    #[command(flatten)]
    pub target: EventTargetArgs,
    #[doc = "Tax treatment kind."]
    #[arg(long, value_enum, value_name = "KIND")]
    pub kind: TreatmentKindArg,
    #[doc = "Non-negative total carryover basis in quote fiat (required for carryover-basis)."]
    #[arg(long, value_name = "AMOUNT")]
    pub basis: Option<String>,
    #[doc = "Quote currency code for carryover-basis, such as USD."]
    #[arg(long, value_name = "CODE")]
    pub fiat: Option<String>,
    #[doc = "RFC 3339 original acquisition timestamp for carryover-basis holding-period tracking."]
    #[arg(long, value_name = "RFC3339")]
    pub acquired_at: Option<String>,
    #[doc = "Optional FMV loss-basis floor (IRC s.1015) no greater than --basis (carryover-basis only)."]
    #[arg(long, value_name = "AMOUNT")]
    pub loss_basis: Option<String>,
}
