#![doc = r" Arguments of connection authorize and deauthorize, which issue and revoke a plugin connection's credential."]

use super::super::{Args, PathBuf, removal};

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams-cli connection authorize --connection 'Acme bank' --key-file clams-account-key.txt\n  clams-cli connection authorize --connection 'Acme bank' --key-stdin --no-open-browser --json < clams-account-key.txt\n\nAuthorizes a plugin connection through its installed plugin. A plugin installed from the Clams plugin registry (https://account.clams.tech/v1/plugins/, or CLAMS_PLUGIN_REGISTRY when set) needs your Clams account key, from --key-file or --key-stdin, to start the authorization. Any other plugin, installed from another URL or a local file, never receives the key: it is refused if you pass one, and the plugin gets an empty key and signs you in on its own page. The plugin returns a page; that page must be an https URL on an origin the plugin's manifest approved, or the authorization is refused. The page is printed to stderr and opened in your browser unless --no-open-browser is given. Approve the connection there; Clams asks the plugin for the answer every 2 seconds until you approve or deny it or --timeout-seconds passes. A connection that already has a saved credential is deauthorized first: the plugin revokes the old credential, which then stops counting toward your Clams account's connections, and it is cleared; if that revocation fails nothing changes and the command exits 1. On approval the credential the plugin returns is saved as the connection's private material in one transaction; it is never printed, is excluded from backups unless --include-credentials is selected, and is handed only to the connection's plugin. The account key is never stored or printed; surrounding whitespace is trimmed, and it must be 1 to 4096 bytes of printable ASCII text. It is never accepted as an argument value.\n\nResults go to stdout; the page, progress and errors go to stderr. JSON uses schema clams.connection-authorize.v1 with connection_id and status: authorized when the credential is saved, or failed with error_code authorization_denied (reason holds the plugin's reason) or authorization_timed_out; nothing is saved on failure. Exit 0 means authorized; 1 means a denied or timed-out authorization, an invalid, missing or refused key, a connection that is not an active plugin connection, a plugin that is not installed, refused a page or failed, or a storage failure; 2 means invalid arguments. Interrupting exits 130 and saves nothing."
)]
pub(crate) struct AuthorizeArgs {
    #[doc = r" Registered plugin connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[doc = r" File holding your Clams account key; only for plugins installed from the Clams plugin registry."]
    #[arg(long, value_name = "FILE", conflicts_with = "key_stdin")]
    pub key_file: Option<PathBuf>,
    #[doc = r" Read your Clams account key from standard input; only for plugins installed from the Clams plugin registry."]
    #[arg(long)]
    pub key_stdin: bool,
    #[doc = r" Print the authorization page without opening a browser."]
    #[arg(long)]
    pub no_open_browser: bool,
    #[doc = r" Seconds to wait for your answer on the authorization page, 1 to 600."]
    #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..=600))]
    pub timeout_seconds: u64,
}

#[derive(Args)]
#[command(after_help = removal::help(
    "Examples:\n  clams-cli connection deauthorize --connection 'Acme bank' --dry-run --json\n  clams-cli connection deauthorize --connection 'Acme bank' --yes\n\nAsks the plugin connection's plugin to revoke its saved credential at the server, then clears the saved credential in one transaction. Records, journals and decisions are kept; the connection syncs again after connection authorize. A connection without a saved credential is reported unchanged and contacts no server. When the revocation fails, the credential stays saved so the revocation can be retried by running the command again; delete the connection to remove it locally without revoking. --dry-run contacts no server.\n\nResults go to stdout; prompts and errors go to stderr. JSON uses schema clams.connection-deauthorize.v1 with connection_id and status: applied when the credential was revoked and cleared, unchanged when none was saved, or dry_run with dry_run=true and would_change. Exit 0 means deauthorized, already deauthorized or previewed; 1 means a failed revocation, a connection that is not an active plugin connection, a plugin that is not installed, declined confirmation or a storage failure; 2 means invalid arguments."
))]
pub(crate) struct DeauthorizeArgs {
    #[doc = r" Registered plugin connection UUID or case-sensitive exact label."]
    #[arg(long, value_name = "UUID_OR_LABEL")]
    pub connection: String,
    #[command(flatten)]
    pub removal: removal::RemovalArgs,
}
