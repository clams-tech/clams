#![doc = "Arguments for applying one policy remedy flag to a retained journal issue."]

use clams_engine::ArchivePurpose;
use clap::{ArgGroup, Args, ValueEnum};
use std::path::PathBuf;

#[derive(Args)]
#[command(
    group(
        ArgGroup::new("remedy")
            .required(true)
            .multiple(false)
            .args(["owned", "purpose", "complete", "spend_set", "allocation"])
    ),
    after_help = r#"Examples:
  clams-cli journals issues resolve --issue '<ISSUE_ID>' --purpose ordinary --dry-run
  clams-cli journals issues resolve --issue '<ISSUE_ID>' --owned false
  clams-cli journals issues resolve --issue '<ISSUE_ID>' --spend-set spend-set.json
  clams-cli journals process

Copy an exact ID from journals issues list; journals issues get --issue ID lists the remedy flags the issue offers. Supply exactly one remedy flag; a remedy the issue does not offer is rejected with the remedies it does offer. Patches one entry in the connection's latest policy, preserving other choices. No provider is contacted. Run journals process to refresh accounting and issues. Repeating an identical choice writes nothing. --dry-run reports the choice and current policy revision without writing.

--owned and --purpose apply to the exact input or output the issue names. --complete asserts whether the connection's historical channel index is complete. --spend-set and --allocation read one JSON choice from a file of at most 2 MiB; the issue supplies the transaction identity. For example:
  spend-set: {"outpoint":{"txid":"<txid>","vout":0},"complete":true,"candidates":[]}
  allocation: {"prevouts":{"<txid>:0":50},"wallets":{"<connection-uuid>":{"received_sats":0,"paid_sats":9,"fee_sats":1,"burn_sats":0}},"outside":{"received_sats":9,"paid_sats":0,"fee_sats":0,"burn_sats":0}}

Allocation ownership uses existing ownership assertions; prevouts only supplies unavailable external input amounts. Allocation value shares are checked when journals process runs; inconsistent shares retain an issue. A spend-set outpoint must match an input retained by the issue. See connection policy set --help for the policy sections.

Results go to stdout; JSON uses schema clams.journals-issues-resolve.v1 with revision, change and status (applied or unchanged); --dry-run returns status=dry_run, dry_run=true and would_change. Human output names the remedy, revision and whether anything would change. Errors go to stderr. Exit 0 means the choice was accepted or dry-run completed, 1 means an unavailable issue/remedy or invalid policy/file/book, and 2 means invalid arguments, including no remedy flag or more than one. Failures leave durable policy unchanged."#
)]
pub(crate) struct ResolveIssueArgs {
    #[doc = "Exact issue ID from journals issues list."]
    #[arg(long)]
    pub issue: String,
    #[doc = "Show the choice and current policy revision without saving it."]
    #[arg(long)]
    pub dry_run: bool,
    #[doc = "Whether the issue's exact input or output is owned."]
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub owned: Option<bool>,
    #[doc = "Economic purpose of the issue's exact input or output."]
    #[arg(long, value_enum)]
    pub purpose: Option<Purpose>,
    #[doc = "Whether the connection's historical channel index is complete."]
    #[arg(long, value_name = "BOOL", action = clap::ArgAction::Set)]
    pub complete: Option<bool>,
    #[doc = "See clams-cli config journals issues resolve --input spend-set. Spend-set assertion JSON file for one input the issue names."]
    #[arg(long, value_name = "FILE")]
    pub spend_set: Option<PathBuf>,
    #[doc = "See clams-cli config journals issues resolve --input allocation. Collaborative value shares and missing external amounts JSON file for the transaction."]
    #[arg(long, value_name = "FILE")]
    pub allocation: Option<PathBuf>,
}

#[doc = "Economic purpose accepted by --purpose."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum Purpose {
    #[doc = "Ordinary wallet value."]
    Ordinary,
    #[doc = "Purpose remains unresolved."]
    Unknown,
    #[doc = "Provably unspendable output; invalid as an input purpose."]
    Burn,
    #[doc = "Channel funding."]
    ChannelFunding,
    #[doc = "Channel settlement or claim."]
    ChannelClaim,
    #[doc = "Channel HTLC."]
    ChannelHtlc,
    #[doc = "Channel anchor."]
    ChannelAnchor,
}

impl From<Purpose> for ArchivePurpose {
    fn from(value: Purpose) -> Self {
        match value {
            Purpose::Ordinary => Self::Ordinary,
            Purpose::Unknown => Self::Unknown,
            Purpose::Burn => Self::Burn,
            Purpose::ChannelFunding => Self::ChannelFunding,
            Purpose::ChannelClaim => Self::ChannelClaim,
            Purpose::ChannelHtlc => Self::ChannelHtlc,
            Purpose::ChannelAnchor => Self::ChannelAnchor,
        }
    }
}
