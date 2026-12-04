#![doc = r" An example Clams connector plugin for Example Bank, a fictional bank. Copy this directory"]
#![doc = r" to start a plugin for a real provider."]
#![doc = r""]
#![doc = r" A connector plugin is a WebAssembly component of the `clams:connector@1.0.0` world in"]
#![doc = r" `wit/connector.wit`. Clams runs it in a sandbox: it can only call `clams:connector/http`,"]
#![doc = r" which reaches only the HTTPS origins its manifest (`example-bank.toml`) approves. The plugin"]
#![doc = r" never sees the user's book; Clams validates what it returns and journals it."]
#![doc = r""]
#![doc = r" Build and install it:"]
#![doc = r""]
#![doc = r" ```text"]
#![doc = r" rustup target add wasm32-unknown-unknown"]
#![doc = r" cargo install --locked wasm-tools"]
#![doc = r" cargo build --release --target wasm32-unknown-unknown"]
#![doc = r" wasm-tools component new target/wasm32-unknown-unknown/release/example_bank.wasm -o example-bank.wasm"]
#![doc = r" clams-cli plugin install ./example-bank.wasm"]
#![doc = r" ```"]
#![doc = r""]
#![doc = r" Build for `wasm32-unknown-unknown`: a `wasm32-wasip2` build imports WASI interfaces the"]
#![doc = r" sandbox refuses. Publish `example-bank.wasm` with `example-bank.toml` beside it at an HTTPS"]
#![doc = r" URL, and users install and update it with `clams-cli plugin install <URL>` and"]
#![doc = r" `clams-cli plugin update`. Raise `version` in the manifest for every release."]
#![doc = r""]
#![doc = r" Example Bank's API, at `https://bank.example`:"]
#![doc = r""]
#![doc = r" - `POST /v1/authorizations` starts an authorization and answers `{url, poll_token}`; the"]
#![doc = r"   user signs in to Example Bank and approves access at `url`."]
#![doc = r" - `POST /v1/authorizations/poll` with the poll token as a bearer token answers"]
#![doc = r"   `{status: pending | authorized | denied, token?, reason?}`."]
#![doc = r" - `POST /v1/revoke` with the access token as a bearer token revokes it."]
#![doc = r" - `GET /v1/transactions?cursor=C` with the access token answers"]
#![doc = r"   `{accounts, transactions, next_cursor, has_more}`, oldest first, or 410 when `C` expired."]

mod api;
mod map;

use crate::bindings::exports::clams::connector::connector::{
    AuthorizationStart, AuthorizationStatus, Guest, License, Mode, Outcome, PageInput, PageOutput,
    PluginError, PluginOption, SyncError,
};

#[doc = r" Bindings generated from `wit/connector.wit`."]
mod bindings {
    wit_bindgen::generate!({ path: "wit", world: "connector-plugin" });
}

#[doc = r" The version of [`map`]; raise it whenever the outcome for an already stored record changes,"]
#[doc = r" and Clams re-maps every stored record through [`Guest::remap`] without refetching."]
const MAPPING_VERSION: u32 = 1;

#[doc = r" The exported connector."]
struct Connector;

impl Guest for Connector {
    #[doc = r" This plugin's manifest declares no `[license]`, so it receives none and signs the user in"]
    #[doc = r" on the bank's own page."]
    fn begin_authorization(
        _license: Option<License>,
        _existing_credential: Option<Vec<u8>>,
        _endpoint: Option<String>,
        _options: Vec<PluginOption>,
    ) -> Result<AuthorizationStart, PluginError> {
        let started = api::begin_authorization().map_err(PluginError::Failed)?;
        Ok(AuthorizationStart {
            url: started.url,
            poll_state: started.poll_token.into_bytes(),
        })
    }

    fn poll_authorization(
        poll_state: Vec<u8>,
        _endpoint: Option<String>,
        _options: Vec<PluginOption>,
    ) -> Result<AuthorizationStatus, PluginError> {
        let polled = api::poll_authorization(&poll_state).map_err(PluginError::Failed)?;
        match (polled.status.as_str(), polled.token) {
            ("pending", _) => Ok(AuthorizationStatus::Pending),
            ("authorized", Some(token)) => Ok(AuthorizationStatus::Authorized(token.into_bytes())),
            ("denied", _) => {
                Ok(AuthorizationStatus::Denied(polled.reason.unwrap_or_else(
                    || "Example Bank denied access".to_owned(),
                )))
            }
            (status, _) => Err(PluginError::Failed(format!(
                "Example Bank answered authorization status {status} without a token"
            ))),
        }
    }

    fn validate_credential(
        _credential: Vec<u8>,
        _license: Option<License>,
        _endpoint: Option<String>,
        _options: Vec<PluginOption>,
    ) -> Result<(), PluginError> {
        Ok(())
    }

    fn revoke(
        credential: Vec<u8>,
        _endpoint: Option<String>,
        _options: Vec<PluginOption>,
    ) -> Result<(), PluginError> {
        api::revoke(&credential).map_err(PluginError::Failed)
    }

    fn sync_page(input: PageInput) -> Result<PageOutput, SyncError> {
        let cursor = match input.mode {
            Mode::Full => None,
            Mode::Incremental => input.cursor,
        };
        let Some(page) =
            api::transactions(&input.credential, cursor.as_deref()).map_err(SyncError::Failed)?
        else {
            return Ok(PageOutput {
                accounts: Vec::new(),
                items: Vec::new(),
                cursor: Vec::new(),
                done: false,
                full_resync_required: true,
                session_state: None,
                updated_credential: None,
            });
        };
        let accounts = page.accounts.iter().map(map::account).collect();
        let items = page
            .transactions
            .iter()
            .map(|transaction| map::item(&page.accounts, transaction))
            .collect::<Result<Vec<_>, _>>()
            .map_err(SyncError::Failed)?;
        Ok(PageOutput {
            accounts,
            items,
            cursor: page.next_cursor.into_bytes(),
            done: !page.has_more,
            full_resync_required: false,
            session_state: None,
            updated_credential: None,
        })
    }

    fn remap(
        _provider_id: String,
        record: Vec<u8>,
        _endpoint: Option<String>,
        _options: Vec<PluginOption>,
    ) -> Result<Outcome, PluginError> {
        map::remap(&record).map_err(PluginError::Failed)
    }

    fn mapping_version() -> u32 {
        MAPPING_VERSION
    }
}

bindings::export!(Connector with_types_in bindings);
