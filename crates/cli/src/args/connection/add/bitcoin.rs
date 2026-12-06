#![doc = "Direct Bitcoin address and public descriptor registration inputs."]

use crate::args::NetworkArg;
use clap::{ArgGroup, Args};
use std::path::PathBuf;

#[derive(Args)]
pub(crate) struct AddressArgs {
    #[doc = "Bitcoin address to track. Repeat for each address, up to 100 addresses."]
    #[arg(long, value_name = "ADDRESS", conflicts_with = "config")]
    pub address: Vec<String>,
    #[doc = "Network for these addresses. Supply when several test networks share an encoding."]
    #[arg(long, value_enum, requires = "address")]
    pub network: Option<NetworkArg>,
    #[doc = "Registered Bitcoin onchain source UUID or exact label; omit when exactly one source serves Bitcoin."]
    #[arg(long, requires = "address", value_name = "SOURCE")]
    pub source: Option<String>,
}

#[derive(Args)]
#[command(group(ArgGroup::new("receive").args(["descriptor_file"]).conflicts_with("config")))]
pub(crate) struct DescriptorArgs {
    #[doc = "UTF-8 text file containing one or more public descriptors (single-path or multipath <0;1>/*), one per nonempty line (`-` for stdin). Repeat for additional files."]
    #[arg(long, value_name = "FILE")]
    pub descriptor_file: Vec<PathBuf>,
    #[doc = "UTF-8 text file containing one or more separate public change descriptors (`-` for stdin)."]
    #[arg(long, requires = "receive", value_name = "FILE")]
    pub change_descriptor_file: Option<PathBuf>,
    #[doc = "Bitcoin network. A mainnet extended public key selects bitcoin; supply --network for test keys or network-independent keys."]
    #[arg(long, value_enum, requires = "receive")]
    pub network: Option<NetworkArg>,
    #[doc = "Registered Bitcoin onchain source UUID or exact label; omit when exactly one source serves Bitcoin."]
    #[arg(long, requires = "receive", value_name = "SOURCE")]
    pub source: Option<String>,
    #[doc = "First included child index for each supplied descriptor (default 0)."]
    #[arg(long, requires = "receive", value_name = "INDEX")]
    pub start: Option<u32>,
    #[doc = "First excluded child index. Scan the full range unless --gap-limit is also set."]
    #[arg(long, requires = "receive", value_name = "INDEX")]
    pub end_exclusive: Option<u32>,
    #[doc = "Stop after this many consecutive unused child addresses per ranged member. Defaults to 20 without --end-exclusive."]
    #[arg(long, requires = "receive", value_name = "COUNT")]
    pub gap_limit: Option<u32>,
}
