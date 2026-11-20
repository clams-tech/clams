#![doc = "Direct Bitcoin address and public descriptor registration inputs."]

use bitcoin::Network;
use clap::{ArgGroup, Args};
use std::path::PathBuf;

#[derive(Args)]
pub(crate) struct AddressArgs {
    #[doc = "Bitcoin address to track. Repeat for each address, up to 100 addresses."]
    #[arg(long, value_name = "ADDRESS", conflicts_with = "config")]
    pub address: Vec<String>,
    #[doc = "Network for these addresses. Supply when several test networks share an encoding."]
    #[arg(long, requires = "address")]
    pub network: Option<Network>,
    #[doc = "Bitcoin source UUID from onchain list; omit when exactly one source serves Bitcoin."]
    #[arg(long, requires = "address", value_name = "UUID")]
    pub source: Option<String>,
}

#[derive(Args)]
#[command(group(ArgGroup::new("receive").args(["descriptor", "descriptor_file"]).conflicts_with("config")))]
pub(crate) struct DescriptorArgs {
    #[doc = "Public receive or multipath Bitcoin output descriptor. Quote the complete descriptor."]
    #[arg(long, value_name = "DESCRIPTOR")]
    pub descriptor: Option<String>,
    #[doc = "UTF-8 text file containing one public receive or multipath descriptor; surrounding whitespace is trimmed."]
    #[arg(long, value_name = "FILE")]
    pub descriptor_file: Option<PathBuf>,
    #[doc = "Public change descriptor, when the wallet exports change separately."]
    #[arg(
        long,
        requires = "receive",
        conflicts_with = "change_descriptor_file",
        value_name = "DESCRIPTOR"
    )]
    pub change_descriptor: Option<String>,
    #[doc = "UTF-8 text file containing the separate public change descriptor."]
    #[arg(long, requires = "receive", value_name = "FILE")]
    pub change_descriptor_file: Option<PathBuf>,
    #[doc = "Bitcoin network. A mainnet extended public key selects bitcoin; supply --network for test keys or network-independent keys."]
    #[arg(long, requires = "receive")]
    pub network: Option<Network>,
    #[doc = "Bitcoin source UUID from onchain list; omit when exactly one source serves Bitcoin."]
    #[arg(long, requires = "receive", value_name = "UUID")]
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
