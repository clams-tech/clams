#![doc = "`PluginSyncFailure`: closed classes of a plugin connection's sync failure; the row's detail names the plugin and why."]

use std::fmt;

#[doc = "Closed class of a plugin connection's sync failure. The plugin's own redacted message is the row's"]
#[doc = "`error_detail`.\n"]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PluginSyncFailure {
    #[doc = "The connection's plugin is not installed on this machine.\n"]
    NotInstalled,
    #[doc = "The installed plugin files cannot be read or are not a loadable connector plugin.\n"]
    Unloadable,
    #[doc = "The plugin broke a sandbox bound: an unapproved origin, wall time, memory, or a crash.\n"]
    Sandbox,
    #[doc = "The plugin reported its saved credential was rejected and must be re-authorized.\n"]
    ReauthorizationRequired,
    #[doc = "The provider rate-limited the plugin.\n"]
    RateLimited,
    #[doc = "The plugin encountered a transient upstream or network failure.\n"]
    Transient,
    #[doc = "The plugin reported its own failure, such as a provider or network error.\n"]
    Failed,
    #[doc = "The plugin returned output the host rejects; nothing of that page was stored.\n"]
    InvalidOutput,
    #[doc = "The plugin asked for a full resync while already resyncing in full.\n"]
    ResyncLoop,
    #[doc = "The plugin's manifest declares a license and none usable is stored or it was rejected.\n"]
    LicenseRequired,
}

impl PluginSyncFailure {
    #[doc = "The stable machine-readable code for this failure.\n"]
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NotInstalled => "plugin_not_installed",
            Self::Unloadable => "plugin_unloadable",
            Self::Sandbox => "plugin_sandbox",
            Self::ReauthorizationRequired => "plugin_reauthorization_required",
            Self::RateLimited => "plugin_rate_limited",
            Self::Transient => "plugin_transient",
            Self::Failed => "plugin_failed",
            Self::InvalidOutput => "plugin_invalid_output",
            Self::ResyncLoop => "plugin_resync_loop",
            Self::LicenseRequired => "plugin_license_required",
        }
    }
}

impl fmt::Display for PluginSyncFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotInstalled => {
                "the connection's plugin is not installed; install it with clams-cli plugin install"
            }
            Self::Unloadable => {
                "the installed plugin cannot be loaded; install it again with clams-cli plugin install"
            }
            Self::Sandbox => "the plugin broke a sandbox bound and was stopped",
            Self::ReauthorizationRequired => {
                "the plugin connection requires re-authorization; run clams-cli connection authorize"
            }
            Self::RateLimited => "the provider rate-limited this plugin; try syncing again later",
            Self::Transient => "the plugin hit a transient upstream error; try syncing again later",
            Self::Failed => "the plugin reported a failure",
            Self::InvalidOutput => {
                "the plugin returned invalid output; nothing of that page was stored"
            }
            Self::ResyncLoop => "the plugin asked for a full resync during a full resync",
            Self::LicenseRequired => {
                "the plugin needs a valid license; fetch it with clams-cli plugin license fetch"
            }
        })
    }
}
