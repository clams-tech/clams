#![doc = "NWC network selection."]
use serde::{Deserialize, Serialize};

#[doc = r" Configured Bitcoin network expected from NWC `get_info`."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NwcNetwork {
    #[doc = r" Bitcoin mainnet."]
    Mainnet,
    #[doc = r" Bitcoin testnet."]
    Testnet,
    #[doc = r" Bitcoin signet."]
    Signet,
    #[doc = r" Bitcoin regtest."]
    Regtest,
}
