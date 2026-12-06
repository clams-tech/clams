#![doc = "Arguments for registering members from Liquid watch-only text exports."]

use clap::Args;
use std::path::PathBuf;

#[derive(Args)]
pub(crate) struct MemberArgs {
    #[doc = "UTF-8 file of confidential watch-only descriptors (elwpkh, elsh(wpkh), or eltr, single-path or multipath <0;1>/*), one per nonempty line. Use - to read stdin. Repeat for additional files (up to 1024 expanded members total)."]
    #[arg(long, value_name = "FILE", conflicts_with = "config")]
    pub descriptor_file: Vec<PathBuf>,
    #[doc = "First included derivation index for each member. Defaults to 0."]
    #[arg(long, requires = "descriptor_file", value_name = "INDEX")]
    pub start: Option<u32>,
    #[doc = "First excluded derivation index for each member (finite range). Omit for gap-limit discovery on ranged descriptors, or 0..1 on fixed descriptors."]
    #[arg(long, requires = "descriptor_file", value_name = "INDEX")]
    pub end_exclusive: Option<u32>,
    #[doc = "Consecutive unused addresses that stop discovery on ranged descriptors. Defaults to 20 when --end-exclusive is omitted."]
    #[arg(long, requires = "descriptor_file", value_name = "COUNT")]
    pub gap_limit: Option<u32>,
    #[doc = "Registered Liquid onchain source UUID or exact label. Omit when exactly one Liquid source is registered."]
    #[arg(long, requires = "descriptor_file", value_name = "SOURCE")]
    pub source: Option<String>,
    #[doc = "Native policy asset ID for a custom Liquid network. Sync infers this for mainnet and testnet."]
    #[arg(long, requires = "descriptor_file", value_name = "ASSET_ID")]
    pub policy_asset: Option<String>,
}
