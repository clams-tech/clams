#![doc = "Posting filters shared by the native balance reports."]

use clap::Args;

#[derive(Args)]
pub(crate) struct PostingFilters {
    #[doc = "Count only postings to this account (UUID, key or label) and its descendants."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub account: Option<String>,
    #[doc = "Count only postings from this connection UUID or label (case-insensitive when unambiguous)."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: Option<String>,
    #[doc = "Count only postings in this asset, by exact code (BTC) or UUID."]
    #[arg(long, value_name = "CODE_OR_UUID")]
    pub asset: Option<String>,
}
