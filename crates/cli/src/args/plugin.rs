#![doc = r" Arguments of the plugin commands, which manage connector plugins, report plugins and CSV templates installed on this machine."]

use super::{Args, PathBuf, Subcommand};
use crate::args::{
    browser_auth::BrowserAuthArgs,
    removal::{ConfirmArgs, RemovalArgs},
};

#[derive(Args)]
pub(crate) struct PluginArgs {
    #[command(subcommand)]
    pub command: PluginCommand,
}

#[derive(Subcommand)]
pub(crate) enum PluginCommand {
    #[doc = "Install a connector, report plugin or CSV template from a file, a URL or the plugin registry after you approve what it may contact."]
    #[command(
        after_help = "Examples:\n  clams plugin install acme\n  clams plugin install https://plugins.example.com/acme.wasm --yes --json\n  clams plugin install ./acme.wasm --manifest acme.toml --dry-run\n  clams plugin install ./exchange.toml\n\nPLUGIN is a plugin id such as acme, which is downloaded from the Clams plugin registry (https://account.clams.tech/v1/plugins/, or CLAMS_PLUGIN_REGISTRY when set) unless --registry names another; an https:// URL ending in NAME.wasm, whose manifest is NAME.toml beside it; or a local WebAssembly component FILE, whose manifest is the file beside it with the .toml extension or the file --manifest names. A CSV template is a standalone NAME.toml file you can install from disk, a publisher URL or the registry. Its world is clams:csv-template/csv-template@1.0.0, and its mapping key contains the Custom importer JSON. Save it on a Custom connection with connection add custom --template ID. A template runs no code and uses no network during import. Write ./NAME for a local file whose name is also a valid plugin id. A URL may use http:// only to a literal loopback address; downloads follow no redirects. The manifest names the plugin id, its version and its world: a connector plugin (clams:connector/connector-plugin@1.0.0) lists the HTTPS origins it may contact (or sets user_endpoint = true for self-hosted services). Connectors can set credential_file = true to accept a read-only credential file; a report plugin (clams:report/report-plugin@1.0.0) imports nothing and can contact no host at all, and names the cost methods it accepts, its tax-year start and the options report export --option sets. A paid plugin of either kind also declares a [license] table: the license server (a bare https:// origin, or http:// to a literal loopback address) that plugin license fetch fetches its license from, and the scope, tax-year (report plugins only) or period; you approve that server with the origins. A manifest for a world version this clams does not run is refused; update clams or install a plugin release built for a supported version. A registry install refuses a manifest for another plugin. When the manifest names a publisher (a minisign public key), the NAME.toml.minisig signature and, if present, the NAME.wasm.minisig component signature must verify with that key and carry the trusted comment clams-plugin <id> <version>; plugins from the Clams plugin registry must be signed by the Clams key (or CLAMS_PLUGIN_REGISTRY_KEY when set), and a plugin installed with a publisher accepts only versions signed by that publisher until you remove it. The component is loaded into the sandbox once to check that it imports nothing but the HTTP interface (a report plugin: nothing at all); it is not run. Installing shows the plugin, its version, its kind and interface version, who signed it or that it is unsigned, and every origin, and its license server and scope, and asks you to type yes at an interactive terminal; scripts, input without a terminal and --json require --yes. --dry-run downloads and validates and reports without prompting or installing. Installing a plugin replaces any installed version of it, keeps the licenses fetched for it, and remembers the URL it came from, which plugin update checks. Plugins live in $CLAMS_HOME/plugins ($HOME/.clams/plugins by default) and serve every book on this machine. A plugin can send what it fetches to any origin you approve, so install only from publishers you trust; the Plugin security section of the Clams README lists what the sandbox guarantees and what it cannot. No book is opened. JSON uses schema clams.plugin-install.v1 with plugin, version, kind (connector, report or csv-template), interface (such as clams:report@1.0.0), origins (empty for a report plugin or CSV template), source (the URL, or null for a local file), publisher (the signing key, or null when unsigned), license ({server, scope}, or null when the plugin needs none) and status (applied or dry_run, with dry_run and would_change). Results go to stdout and errors to stderr. Exit 0 means installed or validated, 1 means an unreadable, undownloadable, invalid or refused plugin, declined or unavailable confirmation, or a write failure, and 2 means invalid arguments."
    )]
    Install(InstallArgs),
    #[doc = "Update plugins installed from a URL or the registry to the newest version their source serves."]
    #[command(
        after_help = "Examples:\n  clams plugin update --dry-run\n  clams plugin update acme --yes --json\n\nDownloads the manifest beside each plugin's remembered URL, updating every plugin installed from a URL or the registry unless PLUGIN names one, and updates each plugin whose served version is higher than the installed one. Plugins installed from a local file are skipped; naming one with PLUGIN fails, so install the new file instead. A source that now serves another plugin id or another kind of plugin, or a version not signed by the plugin's publisher, fails without updating anything. Updating shows each plugin, both versions, every origin the new version may contact and which of them are new, its license server and scope and whether they changed, and asks you to type yes at an interactive terminal; scripts, input without a terminal and --json require --yes. --dry-run reports available updates without prompting or installing. Each new component is loaded into the sandbox once before it replaces the installed version, and the licenses fetched for the plugin are kept. No book is opened. JSON uses schema clams.plugin-update.v1 with plugins: [{plugin, installed_version, available_version, kind, interface, origins, added_origins, license, license_changed, source, publisher, updated}], where license is the new version's {server, scope} or null and license_changed is true when its license server or scope differs from the installed version's, in plugin id order, failures: [{plugin, source, error}] and status (applied, unchanged when nothing is newer, or dry_run, with dry_run and would_change). Exit 0 means updated, up to date or validated with no failures; 1 means any update failed, a plugin is not installed or was installed from a file, or confirmation was declined or unavailable; 2 means invalid arguments."
    )]
    Update(UpdateArgs),
    #[doc = "List the installed plugins, their kind and interface version, the origins each may contact and where each came from."]
    #[command(
        after_help = "Examples:\n  clams plugin list\n  clams plugin list --json\n\nUse plugin get ID for connector authorization, endpoint/options or report settings. Reads CLAMS_HOME/plugins ($HOME/.clams/plugins by default) without opening a book or contacting a provider. JSON uses schema clams.plugin-list.v1 with items: [{plugin, version, kind, interface, origins, source, publisher, license}] in plugin id order, where kind is connector, report or csv-template and interface is the interface version the plugin targets, such as clams:connector@1.0.0, where source is the URL the plugin was installed from or null for a local file, publisher is the key the plugin is pinned to or null when unsigned, and license is {server, scope} for a plugin that needs a license or null. --plain prints one tab-separated row per plugin with its kind, its interface, its origins joined by spaces (none for a report plugin or CSV template), its source, or local file, its publisher, or unsigned, and its license as SERVER (SCOPE), or none. Exit 0 means listed and 1 means the plugin directory or a manifest could not be read."
    )]
    List,
    #[doc = "Inspect one installed plugin's manifest, connector options and report export settings."]
    #[command(
        after_help = "Examples:\n  clams plugin get acme-tax --json\n  clams plugin get acme-bank --json\n\nReads the installed manifest offline without opening a book, running the plugin or requiring a license. JSON returns clams.plugin-get.v1 with plugin metadata, authorization (browser or credential_file for connectors, null otherwise), connector ({user_endpoint, options} for connectors, null otherwise), and report (null for connectors and CSV templates). Both connector and report options include each name, kind, description, required flag, default and choices when restricted. A null default means omission supplies no value. Null selection_scopes accepts every supported scope. Exit 0 means described, 1 means unavailable and 2 means invalid arguments."
    )]
    Get {
        #[doc = "Installed plugin id from plugin list."]
        #[arg(value_name = "PLUGIN")]
        plugin: clams_journal::plugin::PluginId,
    },
    #[doc = "Fetch the license you bought for a paid plugin from the license server its manifest names."]
    License(LicenseArgs),
    #[doc = "Delete an installed plugin that no connection of this book uses."]
    #[command(
        after_help = "Examples:\n  clams plugin delete acme\n  clams plugin delete acme --yes --json\n\nDeletes every installed version of the plugin and the licenses fetched for it from $CLAMS_HOME/plugins ($HOME/.clams/plugins by default). Deletion is refused while a connection of the selected book syncs through the plugin; delete those connections first. Other books on this machine are not checked, and their plugin connections fail to sync until the plugin is installed again. No provider is contacted. JSON uses schema clams.plugin-delete.v1 with plugin and status (applied or dry_run, with dry_run and would_change). This removal asks you to type yes at an interactive terminal and requires --yes in scripts, without a terminal on stdin or with --json; --dry-run (also allowed with --yes) never prompts or writes and reports status=dry_run, and declining, end of input or unavailable confirmation leaves the plugin installed and exits 1. Exit 0 means deleted or validated, 1 means the plugin is not installed or is in use, or the deletion failed, and 2 means invalid arguments."
    )]
    Delete(RemoveArgs),
}

#[derive(Args)]
pub(crate) struct InstallArgs {
    #[doc = "A registry plugin id, an HTTPS URL, a local WebAssembly component, or a standalone CSV template TOML."]
    #[arg(value_name = "PLUGIN")]
    pub plugin: String,
    #[doc = "A local FILE's manifest; defaults to FILE with the .toml extension."]
    #[arg(long, value_name = "FILE")]
    pub manifest: Option<PathBuf>,
    #[doc = "The registry a plugin id is downloaded from, as PLUGIN.wasm and PLUGIN.toml under this URL; defaults to the Clams plugin registry."]
    #[arg(long, value_name = "URL")]
    pub registry: Option<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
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

#[doc = "The Clams plugin registry: `CLAMS_PLUGIN_REGISTRY` when set, else `https://account.clams.tech/v1/plugins/`, always ending in `/`."]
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
pub(crate) struct LicenseArgs {
    #[command(subcommand)]
    pub command: LicenseCommand,
}

#[derive(Subcommand)]
pub(crate) enum LicenseCommand {
    #[doc = "Fetch your license for an installed paid plugin from its license server and store it beside the plugin."]
    #[command(
        after_help = "Examples:\n  clams plugin license fetch acme-tax --tax-year 2025\n  clams plugin license fetch acme-tax --tax-year 2025 --key-file license-key.txt\n  clams plugin license fetch acme-bank --key-stdin --json < license-key.txt\n\nA paid plugin's manifest declares a [license] table naming its publisher's license server, which you approved when installing it, and the license scope: tax-year, one license per tax year, or period, one license for the period in force, which a later fetch replaces. Buy the license on the publisher's own page, which issues you a key; then this command sends one POST to the license server's /v1/licenses with the key as a bearer token and a JSON body holding only the plugin id and, for a tax-year license, --tax-year. When neither --key-file nor --key-stdin is given on an interactive terminal, clams prompts for the key without echoing it. No accounting data is sent, and the request follows no redirects. The key goes only to that license server: it is never stored, printed or passed to a plugin, and is never accepted as an argument value; surrounding whitespace is trimmed, and it must be 1 to 4096 bytes of printable ASCII text. --tax-year (2009 to 2099) is required for a tax-year license and refused for a period license. Results go to stdout and errors to stderr. JSON uses schema clams.plugin-license-fetch.v1."
    )]
    Fetch(LicenseFetchArgs),
    #[doc = "Sign in through your browser at the plugin's license server to fetch and store your license without copying a key."]
    #[command(
        after_help = "Examples:\n  clams plugin license login mercury\n  clams plugin license login acme-tax --tax-year 2025 --no-open-browser\n\nStarts a browser login session at the license server declared in the installed plugin's manifest, prints the server's sign-in page on stderr (as clams.browser-approval.v1 JSON with --json), opens it unless --no-open-browser is given, waits until approval completes, and stores the issued license beside the plugin. JSON uses schema clams.plugin-license-login.v1."
    )]
    Login(LicenseLoginArgs),
    #[doc = "Inspect stored licenses and claim expiry dates for installed paid plugins without contacting any server."]
    #[command(
        after_help = "Examples:\n  clams plugin license status\n  clams plugin license status mercury --json\n\nReads stored licenses from $CLAMS_HOME/plugins ($HOME/.clams/plugins by default) offline and displays parsed clams-license v1 claim fields and validity windows. Plugins still perform cryptographic signature verification when invoked. JSON uses schema clams.plugin-license-status.v1."
    )]
    Status(LicenseStatusArgs),
}

#[derive(Args)]
pub(crate) struct LicenseFetchArgs {
    #[doc = "The id of the installed plugin."]
    #[arg(value_name = "PLUGIN")]
    pub plugin: String,
    #[doc = "The year the licensed tax year starts in, 2009 to 2099; only for a plugin licensed per tax year."]
    #[arg(long, value_name = "YEAR")]
    pub tax_year: Option<i32>,
    #[doc = "File holding the key the plugin's license server issued you."]
    #[arg(long, value_name = "FILE", conflicts_with = "key_stdin")]
    pub key_file: Option<PathBuf>,
    #[doc = "Read the key the plugin's license server issued you from standard input."]
    #[arg(long)]
    pub key_stdin: bool,
}

#[derive(Args)]
pub(crate) struct LicenseLoginArgs {
    #[doc = "The id of the installed plugin."]
    #[arg(value_name = "PLUGIN")]
    pub plugin: String,
    #[doc = "The year the licensed tax year starts in, 2009 to 2099; only for a plugin licensed per tax year."]
    #[arg(long, value_name = "YEAR")]
    pub tax_year: Option<i32>,
    #[command(flatten)]
    pub browser: BrowserAuthArgs,
}

#[derive(Args)]
pub(crate) struct LicenseStatusArgs {
    #[doc = "Inspect only this installed plugin; defaults to every installed plugin that needs or has a license."]
    #[arg(value_name = "PLUGIN")]
    pub plugin: Option<String>,
}

#[derive(Args)]
pub(crate) struct UpdateArgs {
    #[doc = "Update only this installed plugin."]
    #[arg(value_name = "PLUGIN")]
    pub plugin: Option<String>,
    #[command(flatten)]
    pub confirm: ConfirmArgs,
}

#[derive(Args)]
pub(crate) struct RemoveArgs {
    #[doc = "The id of the installed plugin."]
    #[arg(value_name = "PLUGIN")]
    pub plugin: String,
    #[command(flatten)]
    pub confirm: RemovalArgs,
}
