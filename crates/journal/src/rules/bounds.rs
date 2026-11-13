#![doc = "Size limits of account rule configuration."]
#[doc = r" Maximum number of known wallets."]
pub const MAX_WALLETS: usize = 1024;

#[doc = r" Maximum number of rules in either configuration layer."]
#[doc = r""]
#[doc = r" Bitcoin and Lightning default generators each fit at [`MAX_WALLETS`]. The"]
#[doc = r" combined rule and byte limits are independent, so combining large generated"]
#[doc = r" configurations can reach either limit earlier."]
pub const MAX_RULES: usize = 8192;

#[doc = r" Maximum number of wallet-wide mappings in either configuration layer."]
pub const MAX_WALLET_RULES: usize = MAX_WALLETS;

#[doc = r" Maximum number of journal and line overrides in either configuration layer."]
pub const MAX_OVERRIDES: usize = 8192;
