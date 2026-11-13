#![doc = "Arguments for the book setup workflow."]

use super::Args;

#[derive(Args)]
#[command(after_help = r#"Examples:
  clams-cli setup
  clams-cli onchain add --kind electrum --label "Home Bitcoin" --url tcp://127.0.0.1:50001
  clams-cli setup --fiat AUD --no-input --json

Prepares a local book with Bitcoin, the standard chart, a selected reporting fiat and at least one Bitcoin onchain source. New fiat assets use currency units, precision 2 and native-fiat valuation. Reports and rates use the saved fiat when --fiat is omitted; their explicit --fiat overrides it for that invocation.

In a terminal, asks for a missing fiat and, when no onchain source is saved, for a new Bitcoin source's kind, label, URL and, for Bitcoin Core, cookie-file path. Prompts go to stderr; Ctrl-C or end of input cancels before configuration is saved. --no-input, --json and non-terminal stdin never prompt and take only --fiat: register the Bitcoin source first with onchain add, then run setup. Existing fiat and sources are retained when omitted; a complete repeat writes nothing. Setup never contacts the provider or reads the cookie file.

Ready means local configuration is saved. Add and configure wallet connections separately, using a saved source's source_id in their configuration, then run connection sync. Setup does not sync wallets, download rates or process journals. Connection networks identify mainnet/testnet/regtest coins; BTC remains one asset.

Results go to stdout; prompts and errors go to stderr. JSON uses schema clams.setup.v1 with status, root, root_id, fiat, fiat_asset_id and onchain_sources. Exit 0 means setup succeeded, exit 1 means missing choices, validation or storage failed, and exit 2 means invalid flags. Invalid choices leave existing configuration unchanged. A storage failure after creating a new book may leave its baseline Bitcoin and standard chart for a retry."#)]
pub(crate) struct SetupArgs {
    #[doc = "Reporting fiat code, such as AUD, USD or EUR. Omit to keep the saved choice."]
    #[arg(long, value_name = "CODE")]
    pub fiat: Option<String>,
    #[doc = "Disable prompts and fail when the fiat or a Bitcoin onchain source is missing."]
    #[arg(long)]
    pub no_input: bool,
}
