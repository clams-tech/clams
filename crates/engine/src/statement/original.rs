#![doc = "The original source row exactly as its family decoder produced it."]

use serde::{Deserialize, Serialize};

#[doc = r" One source row exactly as its family decoder produced it, stored once at import."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) enum Original {
    #[doc = r" A River Account Activity row."]
    River(Box<clams_source::river::RiverRow>),
    #[doc = r" A Phoenix or Phoenixd payment-history row."]
    Phoenix(Box<clams_source::phoenix::PhoenixRow>),
    #[doc = r" A mapped Custom CSV row."]
    Custom(Box<clams_source::custom::CustomRow>),
    #[doc = "A mapped Bitcoin CSV row with source coordinates and transaction identity."]
    Onchain(super::chain_row::OriginalRow),
    #[doc = "A mapped Liquid CSV row and the original coordinates of its evidence."]
    Liquid(super::chain_row::OriginalRow),
}

impl Original {
    pub(crate) const fn row_number(&self) -> u64 {
        match self {
            Self::River(row) => row.provenance.row_number,
            Self::Phoenix(row) => row.provenance.row_number,
            Self::Custom(row) => row.provenance.row_number,
            Self::Onchain(row) | Self::Liquid(row) => row.row_number,
        }
    }
}
