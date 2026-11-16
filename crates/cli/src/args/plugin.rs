#![doc = r" Arguments of the plugin commands, which manage the connector plugins installed on this machine."]

use super::{Args, PathBuf, Subcommand};
use crate::args::removal::RemovalArgs;

#[derive(Args)]
pub(crate) struct PluginArgs {
    #[command(subcommand)]
    pub command: PluginCommand,
}

#[derive(Subcommand)]
pub(crate) enum PluginCommand {
    #[doc = "Install a connector plugin after you approve the origins its manifest lets it contact."]
    #[command(
        after_help = "Examples:\n  clams-cli plugin install mercury.wasm\n  clams-cli plugin install mercury.wasm --manifest mercury.toml --yes --json\n\nReads the WebAssembly component FILE and its manifest: by default the file beside it with the same name and the .toml extension, or the file --manifest names. The manifest names the plugin id, its version and the HTTPS origins the plugin may contact; the plugin can reach no other host. The component is loaded into the sandbox once to check that it imports nothing but the HTTP interface; it is not run. Installing shows the plugin, its version and every origin, and asks you to type yes at an interactive terminal; scripts, input without a terminal and --json require --yes. --dry-run validates and reports without prompting or installing. Installing a plugin replaces any installed version of it. Plugins live in $HOME/.clams/plugins and serve every book on this machine. No book is opened and no provider is contacted. JSON uses schema clams.plugin-install.v1 with plugin, version, origins and status (applied or dry_run, with dry_run and would_change). Results go to stdout and errors to stderr. Exit 0 means installed or validated, 1 means an unreadable, invalid or refused plugin, declined or unavailable confirmation, or a write failure, and 2 means invalid arguments."
    )]
    Install(InstallArgs),
    #[doc = "List the installed connector plugins and the origins each may contact."]
    #[command(
        after_help = "Reads $HOME/.clams/plugins without opening a book or contacting a provider. JSON uses schema clams.plugin-list.v1 with plugins: [{plugin, version, origins}] in plugin id order. --plain prints one tab-separated row per plugin with its origins joined by spaces. Exit 0 means listed and 1 means the plugin directory or a manifest could not be read."
    )]
    List,
    #[doc = "Remove an installed connector plugin that no connection of this book uses."]
    #[command(
        after_help = "Examples:\n  clams-cli plugin remove --plugin mercury\n  clams-cli plugin remove --plugin mercury --yes --json\n\nRemoves every installed version of the plugin from $HOME/.clams/plugins. Removal is refused while a connection of the selected book syncs through the plugin; delete those connections first. Other books on this machine are not checked, and their plugin connections fail to sync until the plugin is installed again. No provider is contacted. JSON uses schema clams.plugin-remove.v1 with plugin and status (applied or dry_run, with dry_run and would_change). This removal asks you to type yes at an interactive terminal and requires --yes in scripts, without a terminal on stdin or with --json; --dry-run (also allowed with --yes) never prompts or writes and reports status=dry_run, and declining, end of input or unavailable confirmation leaves the plugin installed and exits 1. Exit 0 means removed or validated, 1 means the plugin is not installed or is in use, or the removal failed, and 2 means invalid arguments."
    )]
    Remove(RemoveArgs),
}

#[derive(Args)]
pub(crate) struct InstallArgs {
    #[doc = "The plugin's WebAssembly component file."]
    #[arg(value_name = "FILE")]
    pub file: PathBuf,
    #[doc = "The plugin's manifest; defaults to FILE with the .toml extension."]
    #[arg(long, value_name = "FILE")]
    pub manifest: Option<PathBuf>,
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
