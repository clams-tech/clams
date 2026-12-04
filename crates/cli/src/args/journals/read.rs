#![doc = "Arguments for filtered journal browsing, counts and single-journal inspection."]

use super::super::Args;

#[derive(Args)]
pub(crate) struct JournalFilters {
    #[doc = "Inclusive RFC 3339 or YYYY-MM-DD lower timestamp bound."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub from: Option<String>,
    #[doc = "Exclusive RFC 3339 or YYYY-MM-DD upper timestamp bound."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub to: Option<String>,
    #[doc = "Require a posting from this connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Require an effective posting account, by UUID or exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub account: Option<String>,
    #[doc = "Exact stored journal kind (run `clams journals list --count --json` to see kinds present in this book)."]
    #[arg(long)]
    pub kind: Option<String>,
    #[doc = "Require a posting in any supplied asset, by exact code (BTC) or UUID; repeat as needed."]
    #[arg(long = "asset", value_name = "CODE_OR_UUID")]
    pub assets: Vec<String>,
    #[doc = "Require every supplied source-event tag; repeat as needed."]
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,
    #[doc = "Case-insensitive substring of the source-event note."]
    #[arg(long)]
    pub note_contains: Option<String>,
}

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams journals list --limit 20\n  clams journals list --tag business --note-contains invoice --json\n  clams journals list --tag business --count --json\n\nReads the fresh published generation offline. Includes excluded events for inspection; reports omit them. Filters select whole journals using effective accounts and live event metadata. Results are oldest first. --from includes its instant and --to excludes it. Omitted bounds are unbounded.\n\nWith --count, returns exact matching counts grouped by posting connection and journal kind using schema clams.journals-count.v1 instead of a journal page. Connection groups can overlap for journals posting to several connections; do not add them to obtain the distinct total.\n\nUse `clams journals list --count --json` to inspect the exact `--kind` values present in the book. Canonical stored kinds include Bitcoin (`receive`, `send`, `transfer`, `consolidation`, `bitcoin.mining`), Lightning (`lightning.receive`, `lightning.send`, `lightning.transfer`, `lightning.rebalance`, `lightning.forward`, `invoice`, `payment`, `payment-part`, `forward`), channels (`channel.open`, `channel.push`, `channel.splice`, `channel.close`, `channel.htlc_resolution`, `channel.sweep`, `channel.anchor`, `channel.penalty`, `channel.penalty_loss`, `channel.rounding`), managed custody (`managed.receive`, `managed.send`, `managed.transfer`, `managed.mining_payout`, `managed.interest_payout`, `deposit`, `withdrawal`, `charges`), Liquid (`liquid.receive`, `liquid.send`, `liquid.transfer`, `liquid.consolidation`, `liquid.issuance`, `liquid.peg`) and `trade`.\n\nEach journal shows its source event_id (EVENT in the table), the identity accepted by `clams metadata get/set/clear`.\n\nJSON uses schema clams.journals-list.v1 with items (each with journal_id and event_id) and next. Pass the opaque next cursor to --cursor with the same filters. Each page returns up to --limit whole journals; continue while next is present. Cursors expire when journals or event metadata change. Results go to stdout; errors go to stderr. Exit 0 includes empty results, 1 means invalid values or unavailable/stale journals, and 2 means invalid arguments."
)]
pub(crate) struct JournalListArgs {
    #[command(flatten)]
    pub filters: JournalFilters,
    #[doc = "Return exact matching counts grouped by connection and kind instead of a journal page."]
    #[arg(long, conflicts_with_all = ["limit", "cursor"])]
    pub count: bool,
    #[doc = "Maximum whole journals in this page, from 1 through 1000."]
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u32).range(1..=1000), value_name = "N")]
    pub limit: u32,
    #[doc = "Opaque continuation cursor from the preceding page; retain the same filters."]
    #[arg(long)]
    pub cursor: Option<String>,
}

#[derive(Args)]
#[command(
    after_help = "Example:\n  clams journals get ID --json\n\nReads one whole journal from the fresh published generation offline, including excluded journals. Shows stable line IDs, original and effective accounts, native amounts, assets and posting connections, plus event metadata. Only active links change effective accounts. event_id is the source event identity accepted by `clams metadata get/set/clear`. JSON uses schema clams.journals-get.v1 with the journal summary and its postings. Results go to stdout. Unknown IDs and unavailable/stale journals exit 1 with an error on stderr; invalid arguments exit 2."
)]
pub(crate) struct JournalGetArgs {
    #[doc = "Journal ID returned by journals list."]
    #[arg(value_name = "JOURNAL_ID")]
    pub journal: String,
}
