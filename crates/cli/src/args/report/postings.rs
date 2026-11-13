#![doc = "Posting filters shared by the native balance reports."]

use clams_ledger::AssetId;
use clap::Args;

#[derive(Args)]
pub(crate) struct PostingFilters {
    #[doc = "Count only postings to this account (UUID or exact label) and its descendants."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub account: Option<String>,
    #[doc = "Count only postings from this connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Count only postings in this asset UUID."]
    #[arg(long, value_name = "UUID")]
    pub asset: Option<AssetId>,
}
