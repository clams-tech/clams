#![doc = "Arguments for filtered journal browsing, counts and single-journal inspection."]

use clams_engine::api::journal::{JournalExcludedFilter, JournalPageOrder};
use clap::ValueEnum;

use super::super::Args;
use crate::args::metadata::list::FieldFilterArg;

#[doc = "Chronological sort order for `journals list`."]
#[derive(Clone, Copy, Default, ValueEnum)]
pub(crate) enum JournalOrderArg {
    #[doc = "Oldest journals first."]
    Asc,
    #[doc = "Newest journals first."]
    #[default]
    Desc,
}

impl From<JournalOrderArg> for JournalPageOrder {
    fn from(value: JournalOrderArg) -> Self {
        match value {
            JournalOrderArg::Asc => Self::Ascending,
            JournalOrderArg::Desc => Self::Descending,
        }
    }
}

#[doc = "How `journals list` treats excluded events."]
#[derive(Clone, Copy, Default, ValueEnum)]
pub(crate) enum ExcludedFilterArg {
    #[doc = "Include both excluded and non-excluded journals."]
    #[default]
    Include,
    #[doc = "Omit excluded journals."]
    Exclude,
    #[doc = "Show only excluded journals."]
    Only,
}

impl From<ExcludedFilterArg> for JournalExcludedFilter {
    fn from(value: ExcludedFilterArg) -> Self {
        match value {
            ExcludedFilterArg::Include => Self::Include,
            ExcludedFilterArg::Exclude => Self::Exclude,
            ExcludedFilterArg::Only => Self::Only,
        }
    }
}

#[derive(Args)]
pub(crate) struct JournalCriteria {
    #[doc = "Inclusive RFC 3339 or YYYY-MM-DD lower timestamp bound."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = "Exclusive RFC 3339 or YYYY-MM-DD upper timestamp bound."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = "Require a posting from this connection UUID or label (case-insensitive when unambiguous)."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Exact stored journal kind (run `clams journals list --count --json` to see kinds present in this book)."]
    #[arg(long)]
    pub kind: Option<String>,
    #[doc = "Exclude exact stored journal kind(s) (for example --exclude-kind payment-part); repeat as needed."]
    #[arg(long = "exclude-kind", value_name = "KIND")]
    pub exclude_kinds: Vec<String>,
    #[doc = "Require a posting in any supplied asset, by exact code (BTC) or UUID; repeat as needed."]
    #[arg(long = "asset", value_name = "CODE_OR_UUID")]
    pub assets: Vec<String>,
    #[doc = "Require every supplied source-event tag (AND); repeat as needed."]
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,
    #[doc = "Require at least one supplied source-event tag (OR); repeat as needed."]
    #[arg(long = "tag-any", value_name = "TAG")]
    pub tags_any: Vec<String>,
    #[doc = "Require every supplied metadata field to be present on the source event; repeat as needed."]
    #[arg(long = "has", value_enum, value_name = "FIELD")]
    pub has_fields: Vec<FieldFilterArg>,
    #[doc = "Exact source event ID to match."]
    #[arg(long, value_name = "EVENT_ID")]
    pub event_id: Option<String>,
    #[doc = "Case-insensitive substring of the source-event note."]
    #[arg(long)]
    pub note_contains: Option<String>,
    #[doc = "Case-insensitive substring matching event ID (including txids/hashes), journal ID, note or tags."]
    #[arg(long, value_name = "TEXT")]
    pub search: Option<String>,
    #[doc = "Require at least one posting with native amount >= DECIMAL (e.g. 100000 for 100k sats)."]
    #[arg(long, value_name = "DECIMAL")]
    pub min_amount: Option<String>,
    #[doc = "Require at least one posting with native amount <= DECIMAL."]
    #[arg(long, value_name = "DECIMAL")]
    pub max_amount: Option<String>,
}

#[derive(Args)]
pub(crate) struct JournalFilters {
    #[command(flatten)]
    pub criteria: JournalCriteria,
    #[doc = "Require an effective posting account, by UUID, key or label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub account: Option<String>,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams journals list --limit 20 --summary --json\n\nJSON schema: clams.journals-list.v1 (--count: clams.journals-count.v1). Run with --help for kinds and filters.",
    after_long_help = "Examples:\n  clams journals list --order desc --limit 20 --summary --json\n  clams journals list --account \"Uncategorized Expense\" --min-amount 100000 --json\n  clams journals list --exclude-kind payment-part --exclude-kind forward --json\n  clams journals list --tag business --count --json\n\nReads the published journal generation offline (pass --allow-stale if stale). Includes excluded events by default (--excluded exclude|only to filter). --fiat defaults to the saved reporting currency. --summary omits per-posting arrays for compact JSON.\n\nCanonical stored --kind values: Bitcoin (`receive`, `send`, `transfer`, `consolidation`, `bitcoin.mining`), Lightning (`invoice`, `payment`, `payment-part`, `forward`), channels (`channel.open`, `channel.push`, `channel.splice`, `channel.close`, `channel.htlc_resolution`, `channel.sweep`, `channel.anchor`, `channel.penalty`, `channel.penalty_loss`, `channel.rounding`), managed custody (`managed.receive`, `managed.send`, `managed.transfer`, `managed.mining_payout`, `managed.interest_payout`, `deposit`, `withdrawal`, `charges`), Liquid (`liquid.receive`, `liquid.send`, `liquid.transfer`, `liquid.consolidation`, `liquid.issuance`, `liquid.peg`) and `trade`.\n\nJSON uses schema clams.journals-list.v1 (or clams.journals-count.v1 with --count)."
)]
pub(crate) struct JournalListArgs {
    #[command(flatten)]
    pub filters: JournalFilters,
    #[doc = "Whether to include, exclude or show only excluded journals."]
    #[arg(long, value_enum, default_value_t = ExcludedFilterArg::Include)]
    pub excluded: ExcludedFilterArg,
    #[doc = "Chronological sort order of returned journals."]
    #[arg(long, value_enum, default_value_t = JournalOrderArg::Desc, conflicts_with = "count")]
    pub order: JournalOrderArg,
    #[doc = "Return exact matching counts grouped by connection and kind instead of a journal page."]
    #[arg(long, conflicts_with_all = ["limit", "cursor", "order"])]
    pub count: bool,
    #[doc = "Optional comma-separated fiat currency codes (e.g. USD,EUR) to value each journal at its timestamp."]
    #[arg(
        long,
        value_delimiter = ',',
        value_name = "CODES",
        conflicts_with = "count"
    )]
    pub fiat: Vec<String>,
    #[doc = "Omit per-posting arrays in JSON output, returning compact account label summaries instead."]
    #[arg(long, conflicts_with = "count")]
    pub summary: bool,
    #[doc = "Maximum whole journals in this page, from 1 through 1000."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = "Opaque continuation cursor from the preceding page; retain the same filters."]
    #[arg(long)]
    pub cursor: Option<String>,
    #[doc = "Allow inspecting the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams journals get ID --json\n\nJSON schema: clams.journals-get.v1. Run with --help for details.",
    after_long_help = "Example:\n  clams journals get ID --json\n  clams journals get PAYMENT_HASH --connection \"LND Main\" --json\n\nReads one whole journal offline (accepting journal ID, event ID, txid or payment hash; use --connection to disambiguate). Shows stable line IDs, original and effective accounts, amounts, transfer_counterparts and event metadata. JSON uses schema clams.journals-get.v1."
)]
pub(crate) struct JournalGetArgs {
    #[doc = "Journal ID, event ID, txid or payment hash returned by journals list."]
    #[arg(value_name = "ID")]
    pub journal: String,
    #[doc = "Optional connection UUID or label to disambiguate a shared payment hash or txid."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Optional comma-separated fiat currency codes (e.g. USD,EUR) to value this journal at its timestamp."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = "Allow inspecting the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
}
