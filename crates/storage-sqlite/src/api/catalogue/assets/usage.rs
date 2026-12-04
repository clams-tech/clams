#![doc = r" What still uses an asset, so deleting it is rejected."]

use std::fmt;

use clams_ledger::ConnectionId;

#[doc = r" What still uses an asset, so it cannot be deleted."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssetUser {
    #[doc = r" The asset is the built-in Bitcoin identity every Bitcoin source needs."]
    BuiltInBitcoin,
    #[doc = r" Another asset's fixed-quote or rate-alias valuation names it."]
    Valuation {
        #[doc = r" Code of the asset whose valuation names it."]
        code: String,
    },
    #[doc = r" Published journal postings, which lots and reports read, are denominated in it."]
    Postings,
    #[doc = r" A Liquid connection's policy asset resolves to it."]
    LiquidConnection(ConnectionId),
    #[doc = r" A plugin connection's retained exchange fill names it."]
    PluginTrade(ConnectionId),
}

impl fmt::Display for AssetUser {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BuiltInBitcoin => formatter
                .write_str("it is the built-in Bitcoin asset that every Bitcoin source needs"),
            Self::Valuation { code } => write!(
                formatter,
                "asset {code} values itself in it; change {code}'s valuation with asset update first"
            ),
            Self::Postings => formatter.write_str(
                "published journal postings, and the lots and reports built from them, use it; delete the connections that hold it and run journals process first",
            ),
            Self::PluginTrade(connection) => write!(
                formatter,
                "connection {connection} has exchange fills in this asset; remove those records before deleting or changing its denomination"
            ),
            Self::LiquidConnection(id) => write!(
                formatter,
                "Liquid connection {id} uses it as its policy asset; delete that connection first"
            ),
        }
    }
}
