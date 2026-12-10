#![doc = r" Command-line argument definitions of the whole CLI."]

pub(crate) mod asset;
pub(crate) mod browser_auth;
pub(crate) mod chart;
pub(crate) mod connection;
pub(crate) mod designation;
pub(crate) mod journals;
pub(crate) mod logs;
pub(crate) mod metadata;
pub(crate) mod onchain;
mod parsing;
pub(crate) mod plugin;
pub(crate) mod rates;
pub(crate) mod removal;
pub(crate) mod report;
pub(crate) mod settings;
pub(crate) mod setup;
pub(crate) mod storage;
pub(crate) mod update;

pub(crate) use parsing::parse;

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(
    name = "clams",
    version,
    propagate_version = true,
    about = crate::helptext::ABOUT,
    after_help = crate::helptext::SHORT_AFTER_HELP,
    after_long_help = crate::helptext::LONG_AFTER_HELP,
    arg_required_else_help = true,
    disable_help_subcommand = false
)]
pub(crate) struct Cli {
    #[doc = r" Local data-root directory."]
    #[doc = r""]
    #[doc = r" Defaults to `$CLAMS_ROOT`, then `$CLAMS_HOME/data` (`$HOME/.clams/data` by default), then `./.clams/data`."]
    #[arg(
        long,
        global = true,
        value_name = "DIR",
        help_heading = "Global Options",
        display_order = 900
    )]
    pub root: Option<PathBuf>,
    #[command(flatten)]
    pub output: OutputFlags,
    #[command(flatten)]
    pub style: StyleFlags,
    #[command(flatten)]
    pub log: LogFlags,
    #[command(subcommand)]
    pub command: Command,
}

impl Cli {
    #[doc = "Selects command-specific output and rejects incompatible global options."]
    #[doc = "# Errors"]
    #[doc = "Returns a conflict for combined output modes or restore with an explicit --root."]
    pub(crate) fn validate(mut self) -> Result<Self, clap::Error> {
        self.output.json |= matches!(self.command, Command::Machine(MachineCommand::Spec { .. }));
        self.output.quiet |= matches!(
            self.command,
            Command::Machine(MachineCommand::Completions { .. })
        );
        let conflict = if self.output.json && self.output.plain {
            Some("the argument '--json' cannot be used with '--plain'; choose one output format")
        } else if self.output.json
            && matches!(
                self.command,
                Command::Machine(MachineCommand::Completions { .. })
            )
        {
            Some("completions writes a shell script; remove --json")
        } else if self.root.is_some()
            && matches!(self.command, Command::Book(BookCommand::Restore(_)))
        {
            Some(
                "--root cannot be used with restore; pass the destination directory as the second argument",
            )
        } else {
            None
        };
        if let Some(message) = conflict {
            use clap::CommandFactory as _;
            return Err(Self::command().error(clap::error::ErrorKind::ArgumentConflict, message));
        }
        Ok(self)
    }
}

#[derive(Args)]
pub(crate) struct OutputFlags {
    #[doc = r" Print results and errors as JSON; conflicts with --plain. Help and version remain text."]
    #[arg(
        long,
        global = true,
        help_heading = "Global Options",
        display_order = 901
    )]
    pub json: bool,
    #[doc = r" Print tables as tab-separated columns and other results as key/value lines; conflicts with --json."]
    #[arg(
        long,
        global = true,
        help_heading = "Global Options",
        display_order = 902
    )]
    pub plain: bool,
    #[doc = r" Suppress progress notices and automatic paging. Results and errors are still printed."]
    #[arg(
        short,
        long,
        global = true,
        help_heading = "Global Options",
        display_order = 903
    )]
    pub quiet: bool,
    #[doc = r" Project --json output to the named comma-separated fields (top-level and collection items)."]
    #[arg(
        long = "fields",
        global = true,
        value_delimiter = ',',
        value_name = "FIELDS",
        help_heading = "Global Options",
        display_order = 904
    )]
    pub json_fields: Vec<String>,
}

#[derive(Args)]
pub(crate) struct LogFlags {
    #[doc = r" Also print this command's log lines to stderr; ignored with --json. `CLAMS_LOG` sets the level."]
    #[arg(
        short,
        long,
        global = true,
        help_heading = "Global Options",
        display_order = 904
    )]
    pub verbose: bool,
}

#[derive(Args)]
pub(crate) struct StyleFlags {
    #[doc = r" Disable colored error text."]
    #[arg(
        long,
        global = true,
        help_heading = "Global Options",
        display_order = 905
    )]
    pub no_color: bool,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    #[command(flatten)]
    Machine(MachineCommand),
    #[doc = "Show book readiness, connections, journals, rates and the next recommended command without modifying anything."]
    Status(crate::status::StatusArgs),
    #[doc = "Show per-connection, per-asset wallet balances with fiat valuations and consolidated totals."]
    Balances(crate::balances::BalancesArgs),
    #[doc = "Set up Bitcoin, the standard chart, a reporting fiat and a Bitcoin data source; guides terminal users through missing choices."]
    Setup(setup::SetupArgs),
    #[doc = "Show, set and unset per-book reporting defaults and proxy choices."]
    Settings(settings::SettingsArgs),
    #[doc = r" Register, configure, sync and import connections."]
    Connection(ConnectionArgs),
    #[doc = r" Publish journals from synced wallets."]
    Journals(JournalsArgs),
    #[doc = r" Register and inspect local Bitcoin onchain data sources."]
    Onchain(onchain::OnchainArgs),
    #[doc = r" Generate accounting reports from the accepted journal generation."]
    Report(ReportArgs),
    #[doc = r" Download and inspect exchange rates used by gain reports."]
    Rates(RatesArgs),
    #[command(flatten)]
    Book(BookCommand),
}

#[doc = "Machine-level commands that do not open a book; they appear among the top-level commands."]
#[derive(Subcommand)]
pub(crate) enum MachineCommand {
    #[doc = "Explain structured command inputs, their fields and editable examples without opening a book."]
    Config(crate::config::ConfigArgs),
    #[doc = "Write a completion script for the selected shell without opening a book."]
    #[command(
        after_help = "Examples:\n  clams completions bash > clams.bash\n  clams completions zsh > _clams",
        after_long_help = "Examples:\n  clams completions bash > clams.bash\n  clams completions zsh > _clams\n\nWrites the selected shell's script to stdout without opening a book or contacting a provider. Output is never paged. --plain is accepted; --json conflicts with this script-only command. Errors go to stderr. Exit 0 means generated, 1 means output failed, and 2 means invalid arguments."
    )]
    Completions {
        #[doc = "Shell that will load the generated completion script."]
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    #[doc = "Print the command tree and declared argument choices as JSON, without opening a book."]
    #[command(
        after_help = "Examples:\n  clams spec --depth 1\n  clams spec report realized-gains\n  clams spec > clams-spec.json",
        after_long_help = "Examples:\n  clams spec --depth 1\n  clams spec report realized-gains\n  clams spec > clams-spec.json\n\nSupply a command path to inspect just that command, including its detailed help, examples and global_args. Omit the path for the full tree, or pass --depth N (for example --depth 1) to bound subcommand expansion. Always writes JSON with schema clams.spec.v1 to stdout and never opens a book or contacts a provider. Each command gives its usage, arguments, constrained argument groups, subcommands and config_reference (the command for its input fields, or null). Leaf commands also declare effect (read_only, mutates_book, mutates_plugins or writes_file), book (none, optional, creates or required), network (offline, network or conditional), and optional boolean supports_dry_run and supports_yes (omitted when false). Global options appear once on the root command with global=true and are omitted from nested subcommand args. Use long or short for the exact flag spelling, or position for a one-based positional argument. Arguments that carry credentials or confidential viewing material set secret=true (omitted when false). min_values and max_values count values per occurrence; null max_values means unbounded. repeatable allows multiple occurrences, and value_delimiter names any delimiter accepted inside one value (such as \",\"). defaults and possible_values are parser declarations. value_descriptions explains choices with declared help. Group members and conflicts refer to argument names. A required group needs at least one member; multiple=false permits at most one. Runtime defaults, conditional requirements and book-dependent choices are explained by the command's --help and config_reference. --json is optional; --plain conflicts with this JSON-only command. Errors go to stderr as clams.error.v1 JSON. Exit 0 means the spec was written, 1 means output failed, and 2 means invalid arguments."
    )]
    Spec {
        #[doc = "Maximum subcommand nesting depth to include (0 for only the selected command). Omit for the full subtree."]
        #[arg(long, value_name = "N")]
        depth: Option<usize>,
        #[doc = "Optional command path, such as settings set or connection add address."]
        #[arg(value_name = "COMMAND")]
        path: Vec<String>,
    },
    #[doc = r" Install, list and remove the connector plugins that plugin connections sync through."]
    Plugin(plugin::PluginArgs),
    #[doc = r" Show or export this machine's redacted log files, to attach when reporting a problem."]
    Logs(logs::LogsArgs),
    #[doc = r" Update this Clams binary to the latest or a chosen signed GitHub Release."]
    #[command(after_help = update::AFTER_HELP)]
    Update(update::UpdateArgs),
}

#[doc = "The commands that edit the book's assets, chart, event metadata or copy the whole book;"]
#[doc = "they appear among the top-level commands."]
#[derive(Subcommand)]
pub(crate) enum BookCommand {
    #[doc = r" Manage asset identities, quantity units and valuation policies."]
    Asset(asset::AssetArgs),
    #[doc = r" Inspect chart accounts and edit their labels, descriptions and custom subaccounts."]
    Chart(chart::ChartArgs),
    #[doc = r" List, inspect, set, clear and prune user metadata on events (notes, tags, exclusion, rates, tax treatments and account remaps)."]
    Metadata(metadata::MetadataArgs),
    #[doc = r" Save, list and remove the acquisition lots a disposal consumes under specific identification."]
    Designation(designation::DesignationArgs),
    #[doc = r" Write a consistent copy of the data root database to a new file. The backup holds every stored fact, including archived sources, statement files and published journals. An existing file is never overwritten."]
    Backup(storage::BackupArgs),
    #[doc = r" Create a new data root from a backup file. Backups that are not Clams v1 root databases are rejected, and an existing destination is never replaced. Published journals are retained; fresh journals can be reported immediately."]
    Restore(storage::RestoreArgs),
}

#[derive(Args)]
pub(crate) struct RatesArgs {
    #[command(subcommand)]
    pub command: rates::RatesCommand,
}

#[derive(Args)]
pub(crate) struct ConnectionArgs {
    #[command(subcommand)]
    pub command: connection::ConnectionCommand,
}

#[derive(Args)]
pub(crate) struct JournalsArgs {
    #[command(subcommand)]
    pub command: journals::JournalsCommand,
}

#[derive(Args)]
#[command(
    after_help = "Start with clams report balance-sheet. If journals are missing or stale, run clams journals process and repeat the report, or pass --allow-stale. For lot and gains reports, inspect the reporting currency and saved methods with clams settings get. Use clams rates sync to fetch missing historical BTC rates."
)]
pub(crate) struct ReportArgs {
    #[command(subcommand)]
    pub command: report::ReportCommand,
}

#[doc = r" Resolves the effective data-root path."]
#[doc = r""]
#[doc = r" The `--root` of the parsed command wins, then `CLAMS_ROOT`, then"]
#[doc = r" `$HOME/.clams/data`, then `./.clams/data`, leaving the rest of `.clams` to"]
#[doc = r" installed binaries."]
pub(crate) fn data_root() -> PathBuf {
    if let Some(root) = crate::presentation::explicit_root() {
        return root;
    }
    if let Some(root) = std::env::var_os("CLAMS_ROOT")
        && !root.is_empty()
    {
        return PathBuf::from(root);
    }
    default_root()
}

#[doc = r" The directory of the connector plugins installed on this machine: `$HOME/.clams/plugins`, else"]
#[doc = r" `./.clams/plugins`."]
pub(crate) fn plugins_dir() -> PathBuf {
    clams_home().join("plugins")
}

fn default_root() -> PathBuf {
    clams_home().join("data")
}

#[doc = r" The machine-level Clams directory: `CLAMS_HOME` when nonempty, else `$HOME/.clams`, else `./.clams`."]
pub(crate) fn clams_home() -> PathBuf {
    if let Some(home) = std::env::var_os("CLAMS_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(home);
    }
    home_dir().map_or_else(|| PathBuf::from(".clams"), |dir| dir.join(".clams"))
}

#[cfg(not(windows))]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(windows)]
fn home_dir() -> Option<PathBuf> {
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(profile));
    }
    let drive = std::env::var_os("HOMEDRIVE").filter(|value| !value.is_empty())?;
    let path = std::env::var_os("HOMEPATH").filter(|value| !value.is_empty())?;
    let mut combined = drive;
    combined.push(path);
    Some(PathBuf::from(combined))
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum Protocol {
    Cln,
    Lnd,
}

#[doc = r" Supported Bitcoin networks accepted by `--network`."]
#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum NetworkArg {
    Bitcoin,
    Testnet,
    Testnet4,
    Signet,
    Regtest,
}

impl From<NetworkArg> for bitcoin::Network {
    fn from(network: NetworkArg) -> Self {
        match network {
            NetworkArg::Bitcoin => Self::Bitcoin,
            NetworkArg::Testnet => Self::Testnet,
            NetworkArg::Testnet4 => Self::Testnet4,
            NetworkArg::Signet => Self::Signet,
            NetworkArg::Regtest => Self::Regtest,
        }
    }
}
