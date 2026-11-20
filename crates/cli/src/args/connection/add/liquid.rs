#![doc = "Arguments for registering members from Liquid watch-only text exports."]

use clap::Args;
use std::path::PathBuf;

#[derive(Args)]
pub(crate) struct MemberArgs {
    #[doc = "UTF-8 file of confidential watch-only descriptors, one per nonempty line. Use - to read stdin. Repeat for other branches. Each file accepts up to 64 KiB. The combined ranges cover up to four members and 100 scripts."]
    #[arg(
        long,
        value_name = "FILE",
        requires = "end_exclusive",
        conflicts_with = "config"
    )]
    pub descriptor_file: Vec<PathBuf>,
    #[doc = "First included derivation index for each member. Defaults to 0."]
    #[arg(long, requires = "descriptor_file", value_name = "INDEX")]
    pub start: Option<u32>,
    #[doc = "First excluded derivation index for each member. Required with --descriptor-file. Use 1 for a fixed key."]
    #[arg(long, requires = "descriptor_file", value_name = "INDEX")]
    pub end_exclusive: Option<u32>,
    #[doc = "Registered Liquid onchain source UUID. Omit when exactly one Liquid source is registered."]
    #[arg(long, requires = "descriptor_file", value_name = "UUID")]
    pub source: Option<String>,
    #[doc = "Native policy asset ID for a custom Liquid network. Sync infers this for mainnet and testnet."]
    #[arg(long, requires = "descriptor_file", value_name = "ASSET_ID")]
    pub policy_asset: Option<String>,
}
