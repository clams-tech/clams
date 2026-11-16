#![doc = r" Arguments of the plugin commands, which manage the connector and report plugins installed on this machine."]

use super::{Args, PathBuf, Subcommand};
use crate::args::removal::RemovalArgs;

#[derive(Args)]
pub(crate) struct PluginArgs {
    #[command(subcommand)]
    pub command: PluginCommand,
}

#[derive(Subcommand)]
pub(crate) enum PluginCommand {
    #[doc = "Install a connector or report plugin from a file, a URL or the plugin registry after you approve what it may contact."]
    #[command(
        after_help = "Examples:\n  clams-cli plugin install acme\n  clams-cli plugin install https://plugins.example.com/acme.wasm --yes --json\n  clams-cli plugin install ./acme.wasm --manifest acme.toml --dry-run\n\nPLUGIN is a plugin id such as acme, which is downloaded from the Clams plugin registry (https://account.clams.tech/v1/plugins/, or CLAMS_PLUGIN_REGISTRY when set) unless --registry names another; an https:// URL ending in NAME.wasm, whose manifest is NAME.toml beside it; or a local WebAssembly component FILE, whose manifest is the file beside it with the .toml extension or the file --manifest names. Write ./NAME for a local file whose name is also a valid plugin id. A URL may use http:// only to a literal loopback address; downloads follow no redirects. The manifest names the plugin id, its version and its world: a connector plugin (clams:connector/connector-plugin@1.0.0) lists the HTTPS origins it may contact and can reach no other host; a report plugin (clams:report/report-plugin@1.0.0) imports nothing and can contact no host at all, and names the cost methods it accepts, its tax-year start and the options report export --option sets. A manifest for a world version this clams-cli does not run is refused; update clams-cli or install a plugin release built for a supported version. A registry install refuses a manifest for another plugin. When the manifest names a publisher (a minisign public key), the NAME.wasm.minisig and NAME.toml.minisig signatures beside the files must verify with that key and carry the trusted comment clams-plugin <id> <version>; plugins from the Clams plugin registry must be signed by the Clams key (or CLAMS_PLUGIN_REGISTRY_KEY when set), and a plugin installed with a publisher accepts only versions signed by that publisher until you remove it. The component is loaded into the sandbox once to check that it imports nothing but the HTTP interface (a report plugin: nothing at all); it is not run. Installing shows the plugin, its version, its kind and interface version, who signed it or that it is unsigned, and every origin, and asks you to type yes at an interactive terminal; scripts, input without a terminal and --json require --yes. --dry-run downloads and validates and reports without prompting or installing. Installing a plugin replaces any installed version of it and remembers the URL it came from, which plugin update checks. Plugins live in $HOME/.clams/plugins and serve every book on this machine. A plugin can send what it fetches to any origin you approve, so install only from publishers you trust; the Plugin security section of the Clams README lists what the sandbox guarantees and what it cannot. No book is opened. JSON uses schema clams.plugin-install.v1 with plugin, version, kind (connector or report), interface (such as clams:report@1.0.0), origins (empty for a report plugin), source (the URL, or null for a local file), publisher (the signing key, or null when unsigned) and status (applied or dry_run, with dry_run and would_change). Results go to stdout and errors to stderr. Exit 0 means installed or validated, 1 means an unreadable, undownloadable, invalid or refused plugin, declined or unavailable confirmation, or a write failure, and 2 means invalid arguments."
    )]
    Install(InstallArgs),
    #[doc = "Update plugins installed from a URL or the registry to the newest version their source serves."]
    #[command(
        after_help = "Examples:\n  clams-cli plugin update --dry-run\n  clams-cli plugin update --plugin acme --yes --json\n\nDownloads the manifest beside each plugin's remembered URL, every plugin installed from a URL or the registry unless --plugin names one, and updates each plugin whose served version is higher than the installed one. Plugins installed from a local file are skipped; --plugin naming one fails, so install the new file instead. A source that now serves another plugin id or another kind of plugin, or a version not signed by the plugin's publisher, fails without updating anything. Updating shows each plugin, both versions, every origin the new version may contact and which of them are new, and asks you to type yes at an interactive terminal; scripts, input without a terminal and --json require --yes. --dry-run reports available updates without prompting or installing. Each new component is loaded into the sandbox once before it replaces the installed version. No book is opened. JSON uses schema clams.plugin-update.v1 with plugins: [{plugin, installed_version, available_version, kind, interface, origins, added_origins, source, publisher, updated}] in plugin id order and status (applied, unchanged when nothing is newer, or dry_run, with dry_run and would_change). Exit 0 means updated, up to date or validated, 1 means a plugin is not installed, was installed from a file, or could not be downloaded, validated or written, or confirmation was declined or unavailable, and 2 means invalid arguments."
    )]
    Update(UpdateArgs),
    #[doc = "List the installed plugins, their kind and interface version, the origins each may contact and where each came from."]
    #[command(
        after_help = "Reads $HOME/.clams/plugins without opening a book or contacting a provider. JSON uses schema clams.plugin-list.v1 with plugins: [{plugin, version, kind, interface, origins, source, publisher}] in plugin id order, where kind is connector or report and interface is the interface version the plugin targets, such as clams:connector@1.0.0, where source is the URL the plugin was installed from or null for a local file, and publisher is the key the plugin is pinned to or null when unsigned. --plain prints one tab-separated row per plugin with its kind, its interface, its origins joined by spaces (none for a report plugin), its source, or local file, and its publisher, or unsigned. Exit 0 means listed and 1 means the plugin directory or a manifest could not be read."
    )]
    List,
    #[doc = "Remove an installed plugin that no connection of this book uses."]
    #[command(
        after_help = "Examples:\n  clams-cli plugin remove --plugin acme\n  clams-cli plugin remove --plugin acme --yes --json\n\nRemoves every installed version of the plugin from $HOME/.clams/plugins. Removal is refused while a connection of the selected book syncs through the plugin; delete those connections first. Other books on this machine are not checked, and their plugin connections fail to sync until the plugin is installed again. No provider is contacted. JSON uses schema clams.plugin-remove.v1 with plugin and status (applied or dry_run, with dry_run and would_change). This removal asks you to type yes at an interactive terminal and requires --yes in scripts, without a terminal on stdin or with --json; --dry-run (also allowed with --yes) never prompts or writes and reports status=dry_run, and declining, end of input or unavailable confirmation leaves the plugin installed and exits 1. Exit 0 means removed or validated, 1 means the plugin is not installed or is in use, or the removal failed, and 2 means invalid arguments."
    )]
    Remove(RemoveArgs),
}

#[derive(Args)]
pub(crate) struct InstallArgs {
    #[doc = "A registry plugin id, an https:// URL ending in NAME.wasm, or a local WebAssembly component file."]
    #[arg(value_name = "PLUGIN")]
    pub plugin: String,
    #[doc = "A local FILE's manifest; defaults to FILE with the .toml extension."]
    #[arg(long, value_name = "FILE")]
    pub manifest: Option<PathBuf>,
    #[doc = "The registry a plugin id is downloaded from, as PLUGIN.wasm and PLUGIN.toml under this URL; defaults to the Clams plugin registry."]
    #[arg(long, value_name = "URL")]
    pub registry: Option<String>,
    #[command(flatten)]
    pub confirm: RemovalArgs,
}

#[doc = "Where a command reads your Clams account key, which only plugins installed from the Clams plugin registry receive."]
#[derive(Args)]
pub(crate) struct AccountKeyArgs {
    #[doc = r" File holding your Clams account key; only for plugins installed from the Clams plugin registry."]
    #[arg(long, value_name = "FILE", conflicts_with = "key_stdin")]
    pub key_file: Option<PathBuf>,
    #[doc = r" Read your Clams account key from standard input; only for plugins installed from the Clams plugin registry."]
    #[arg(long)]
    pub key_stdin: bool,
}

#[doc = "The Clams plugin registry."]
const REGISTRY: &str = "https://account.clams.tech/v1/plugins/";

#[doc = "The minisign public key every plugin in the Clams plugin registry is signed with."]
const CLAMS_PUBLISHER_KEY: &str = "RWSWmdUZMKk7/zCwu71CL0uB6mxr5ZPe0PbLmSRmigJsjA1JchM+XrHM";

#[doc = "The key the Clams plugin registry signs with: `CLAMS_PLUGIN_REGISTRY_KEY` when set, for a registry you run yourself, else the Clams publisher key."]
pub(crate) fn clams_registry_key() -> crate::storage::CliResult<clams_engine::plugins::PublisherKey>
{
    let key = match std::env::var("CLAMS_PLUGIN_REGISTRY_KEY") {
        Ok(value) if !value.is_empty() => value,
        Ok(_) | Err(std::env::VarError::NotPresent | std::env::VarError::NotUnicode(_)) => {
            CLAMS_PUBLISHER_KEY.to_owned()
        }
    };
    Ok(clams_engine::plugins::PublisherKey::parse(&key)?)
}

#[doc = "The Clams plugin registry: `CLAMS_PLUGIN_REGISTRY` when set, else `https://account.clams.tech/v1/plugins/`, always ending in `/`. Only plugins installed from it receive your Clams account key."]
pub(crate) fn clams_registry() -> String {
    let registry = match std::env::var("CLAMS_PLUGIN_REGISTRY") {
        Ok(value) if !value.is_empty() => value,
        Ok(_) | Err(std::env::VarError::NotPresent | std::env::VarError::NotUnicode(_)) => {
            REGISTRY.to_owned()
        }
    };
    if registry.ends_with('/') {
        registry
    } else {
        format!("{registry}/")
    }
}

#[derive(Args)]
pub(crate) struct UpdateArgs {
    #[doc = "Update only this installed plugin."]
    #[arg(long, value_name = "ID")]
    pub plugin: Option<String>,
    #[command(flatten)]
    pub confirm: RemovalArgs,
}

#[derive(Args)]
pub(crate) struct RemoveArgs {
    #[doc = "The id of the installed plugin."]
    #[arg(long, value_name = "ID")]
    pub plugin: String,
    #[command(flatten)]
    pub confirm: RemovalArgs,
}
