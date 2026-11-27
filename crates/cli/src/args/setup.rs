#![doc = "Arguments for the book setup workflow."]

use super::Args;

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams setup\n  clams setup --fiat USD --onchain-kind electrum --onchain-url tcp://127.0.0.1:50001 --no-input\n\nCreates and prepares a local book with Bitcoin, the standard chart, a reporting fiat and a Bitcoin onchain source. Run `clams setup --help` for full details.",
    after_long_help = r#"Examples:
  clams setup
  clams setup --fiat AUD --onchain-kind electrum --onchain-label "Home Bitcoin" --onchain-url tcp://127.0.0.1:50001 --no-input --json

Creates the local book on first use and prepares it with Bitcoin, the standard chart, a selected reporting fiat and at least one Bitcoin onchain source. New fiat assets use currency units, precision 2 and native-fiat valuation. Reports and rates use the saved fiat when --fiat is omitted; their explicit --fiat overrides it for that invocation.

Setup is the only command that creates an empty book, and restore creates one from a backup; every other command that reads or writes a book fails on a missing book and names setup. The --onchain-* flags describe a Bitcoin source the book must have, as onchain add would save it with the default timeout. A saved source with the same label and settings is reused; the same label with other settings is rejected. In a terminal, asks for a missing fiat and, when no Bitcoin source is saved or --onchain-* flags are partial, for the missing source kind, label, URL and, for Bitcoin Core, cookie-file path. The fiat and source kind are chosen from a numbered list by number or by name in any case. Prompts go to stderr; Ctrl-C or end of input cancels before configuration is saved. --no-input, --json and non-terminal stdin never prompt and fail naming the missing flag. Existing fiat and sources are retained when omitted; a complete repeat writes nothing. Setup never contacts the provider or reads the cookie file.

Ready means local configuration is saved. Add and configure wallet connections separately, omitting source_id when there is one matching source or selecting its UUID when several exist, then run connection sync. Setup does not sync wallets, download rates or process journals. Connection networks identify mainnet/testnet/regtest coins; BTC remains one asset.

Results go to stdout; prompts and errors go to stderr. JSON uses schema clams.setup.v1 with status, root, root_id, fiat, fiat_asset_id and onchain_sources. Exit 0 means setup succeeded, exit 1 means missing choices, validation or storage failed, and exit 2 means invalid flags. Invalid choices leave existing configuration unchanged. A storage failure after creating a new book may leave its baseline Bitcoin and standard chart for a retry."#
)]
pub(crate) struct SetupArgs {
    #[doc = "Reporting fiat code, such as AUD, USD or EUR. Omit to keep the saved choice."]
    #[arg(long, value_name = "CODE")]
    pub fiat: Option<String>,
    #[doc = "Bitcoin source kind."]
    #[arg(long, value_enum, value_name = "KIND")]
    pub onchain_kind: Option<crate::args::onchain::OnchainKind>,
    #[doc = "Unique display label of the Bitcoin source; defaults from --onchain-kind when omitted with --onchain-url."]
    #[arg(long, value_name = "LABEL")]
    pub onchain_label: Option<String>,
    #[doc = "Bitcoin source URL, such as Electrum `tcp://127.0.0.1:50001`."]
    #[arg(long, value_name = "URL")]
    pub onchain_url: Option<String>,
    #[doc = "Bitcoin Core cookie-file path, read when the source is used. Required for `bitcoin-rpc` only."]
    #[arg(long, value_name = "PATH")]
    pub onchain_cookie: Option<String>,
    #[doc = "Disable prompts and fail when the fiat or a Bitcoin onchain source is missing."]
    #[arg(long)]
    pub no_input: bool,
}
