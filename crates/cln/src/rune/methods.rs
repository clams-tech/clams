#![doc = r" The read-only CLN methods Clams calls to account for a node's full balance."]
use std::fmt;

#[doc = r" Every method a Clams sync calls; a rune must allow all of them."]
pub(crate) const CLN_REQUIRED_METHODS: [&str; 10] = [
    "getinfo",
    "listchannelmoves",
    "listchainmoves",
    "listpeerchannels",
    "listfunds",
    "listtransactions",
    "listclosedchannels",
    "listinvoices",
    "listforwards",
    "listsendpays",
];

#[doc = r" The `lightning-cli` command that creates the least-privilege rune Clams needs."]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClnCreateRuneCommand;

impl fmt::Display for ClnCreateRuneCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("lightning-cli createrune restrictions='[[")?;
        for (index, method) in CLN_REQUIRED_METHODS.iter().enumerate() {
            if index > 0 {
                formatter.write_str(",")?;
            }
            write!(formatter, "\"method={method}\"")?;
        }
        formatter.write_str("]]'")
    }
}
