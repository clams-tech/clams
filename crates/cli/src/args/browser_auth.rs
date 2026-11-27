#![doc = "Shared browser-approval options for plugin authorization and license login."]

use clap::Args;

#[doc = "Controls browser launch and approval wait timeout for browser-based flows."]
#[derive(Args, Clone, Copy)]
pub(crate) struct BrowserAuthArgs {
    #[doc = "Print the sign-in or authorization URL instead of launching a browser."]
    #[arg(long)]
    pub no_open_browser: bool,
    #[doc = "Seconds to wait for browser approval, 1 to 600 [default: 600]."]
    #[arg(
        long,
        value_name = "SECONDS",
        value_parser = clap::value_parser!(u64).range(1..=600)
    )]
    pub timeout_seconds: Option<u64>,
}

impl BrowserAuthArgs {
    #[doc = "Default browser approval wait timeout in seconds."]
    pub(crate) const DEFAULT_TIMEOUT_SECONDS: u64 = 600;

    #[doc = "Effective timeout in seconds, defaulting to 600."]
    pub(crate) fn timeout_seconds(self) -> u64 {
        self.timeout_seconds
            .unwrap_or(Self::DEFAULT_TIMEOUT_SECONDS)
    }
}
