#![doc = "How the Liquid provider's current tip relates to the tip the archive stored."]

use clams_storage_sqlite::{ChainTip, LiquidHeader};

#[doc = "How the provider's current tip relates to the tip the archive stored."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TipRelation {
    Unchanged,
    Advanced,
    Reorged,
}

pub(super) const fn chain_tip(header: &LiquidHeader) -> ChainTip {
    ChainTip {
        height: header.height,
        hash: header.hash,
    }
}

#[doc = "Compares the provider's answer with what the same provider gave us before."]
#[doc = ""]
#[doc = "`at_stored` is the provider's header at the stored height, fetched only when the tip moved forward."]
pub(super) fn relate(
    stored: ChainTip,
    current: &LiquidHeader,
    at_stored: Option<&LiquidHeader>,
) -> TipRelation {
    if current.height < stored.height {
        return TipRelation::Reorged;
    }
    if current.height == stored.height {
        return if current.hash == stored.hash {
            TipRelation::Unchanged
        } else {
            TipRelation::Reorged
        };
    }
    match at_stored {
        Some(header) if header.hash == stored.hash => TipRelation::Advanced,
        Some(_) | None => TipRelation::Reorged,
    }
}
