#![doc = r" The public Liquid networks whose policy asset Clams infers from the genesis hash."]

use elements::hashes::{Hash as _, sha256};
use elements::{AssetId, BlockHash};

#[doc = r" Liquid mainnet (`liquidv1`) genesis block hash, in internal byte order."]
#[doc = r""]
#[doc = r" Matches `GENESIS_LIQUID` in `lwk_common` 0.19 `src/network.rs`; displayed as"]
#[doc = r" `1466275836220db2944ca059a3a10ef6fd2ea684b0688d2c379296888a206003`."]
const LIQUID_MAINNET_GENESIS: [u8; 32] = [
    0x03, 0x60, 0x20, 0x8a, 0x88, 0x96, 0x92, 0x37, 0x2c, 0x8d, 0x68, 0xb0, 0x84, 0xa6, 0x2e, 0xfd,
    0xf6, 0x0e, 0xa1, 0xa3, 0x59, 0xa0, 0x4c, 0x94, 0xb2, 0x0d, 0x22, 0x36, 0x58, 0x27, 0x66, 0x14,
];

#[doc = r" Liquid testnet genesis block hash, in internal byte order."]
#[doc = r""]
#[doc = r" Matches `GENESIS_LIQUID_TESTNET` in `lwk_common` 0.19 `src/network.rs`; displayed as"]
#[doc = r" `a771da8e52ee6ad581ed1e9a99825e5b3b7992225534eaa2ae23244fe26ab1c1`."]
const LIQUID_TESTNET_GENESIS: [u8; 32] = [
    0xc1, 0xb1, 0x6a, 0xe2, 0x4f, 0x24, 0x23, 0xae, 0xa2, 0xea, 0x34, 0x55, 0x22, 0x92, 0x79, 0x3b,
    0x5b, 0x5e, 0x82, 0x99, 0x9a, 0x1e, 0xed, 0x81, 0xd5, 0x6a, 0xee, 0x52, 0x8e, 0xda, 0x71, 0xa7,
];

#[doc = r" Liquid testnet policy asset (tL-BTC)."]
#[doc = r""]
#[doc = r" Matches `LIQUID_TESTNET_POLICY_ASSET` in `lwk_common` 0.19 `src/network.rs`; displayed as"]
#[doc = r" `144c654344aa716d6f3abcc1ca90e5641e4e2a7f633bc09fe3baf64585819a49`. The mainnet policy"]
#[doc = r" asset is `elements::AssetId::LIQUID_BTC`."]
const LIQUID_TESTNET_POLICY_ASSET: AssetId = AssetId::from_inner(sha256::Midstate([
    0x49, 0x9a, 0x81, 0x85, 0x45, 0xf6, 0xba, 0xe3, 0x9f, 0xc0, 0x3b, 0x63, 0x7f, 0x2a, 0x4e, 0x1e,
    0x64, 0xe5, 0x90, 0xca, 0xc1, 0xbc, 0x3a, 0x6f, 0x6d, 0x71, 0xaa, 0x44, 0x43, 0x65, 0x4c, 0x14,
]));

#[doc = r" The Liquid mainnet (`liquidv1`) genesis block hash, the network of a Liquid wallet that"]
#[doc = r" has neither synced nor been imported on another network."]
#[must_use]
pub fn liquid_mainnet_genesis() -> BlockHash {
    BlockHash::from_byte_array(LIQUID_MAINNET_GENESIS)
}

const LIQUID_MAINNET_GENESIS_HEX: &str =
    "1466275836220db2944ca059a3a10ef6fd2ea684b0688d2c379296888a206003";
const LIQUID_TESTNET_GENESIS_HEX: &str =
    "a771da8e52ee6ad581ed1e9a99825e5b3b7992225534eaa2ae23244fe26ab1c1";
const LIQUID_REGTEST_GENESIS_HEX: &str =
    "cd179c84c35f51825f20a3b91a18d45f0c53b5ceb744a5b6ef8f0babe809396f";

#[doc = r" Friendly display name for Liquid mainnet/testnet/regtest genesis hashes, falling back to `liquid:<hash>`."]
#[must_use]
pub fn liquid_network_name(genesis_hex: &str) -> String {
    if genesis_hex.eq_ignore_ascii_case(LIQUID_MAINNET_GENESIS_HEX) {
        "liquid".to_owned()
    } else if genesis_hex.eq_ignore_ascii_case(LIQUID_TESTNET_GENESIS_HEX) {
        "liquid-testnet".to_owned()
    } else if genesis_hex.eq_ignore_ascii_case(LIQUID_REGTEST_GENESIS_HEX) {
        "liquid-regtest".to_owned()
    } else {
        format!("liquid:{genesis_hex}")
    }
}

#[doc = r" The policy asset of Liquid mainnet or testnet, or `None` for any other genesis."]
#[must_use]
pub(super) fn known_policy_asset(genesis: &BlockHash) -> Option<AssetId> {
    match genesis.to_byte_array() {
        LIQUID_MAINNET_GENESIS => Some(AssetId::LIQUID_BTC),
        LIQUID_TESTNET_GENESIS => Some(LIQUID_TESTNET_POLICY_ASSET),
        _ => None,
    }
}
