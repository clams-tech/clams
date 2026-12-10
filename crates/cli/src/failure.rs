#![doc = r" CLI failure chain formatting and error context."]

mod classify;

use std::error::Error;
use std::fmt;

pub(crate) use classify::classify_headline;
use classify::{classify_domain, classify_storage};

#[doc = r" A user-facing error that keeps the error it was raised from as its source."]
#[derive(Debug)]
struct Chained {
    outer: Box<dyn Error>,
    source: Box<dyn Error>,
}

impl fmt::Display for Chained {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.outer, formatter)
    }
}

impl Error for Chained {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.source.as_ref())
    }
}

fn chain(outer: Box<dyn Error>, source: Box<dyn Error>) -> Box<dyn Error> {
    Box::new(Chained { outer, source })
}

#[doc = r" Wrap a source error with a user-facing message, keeping the source for the"]
#[doc = r" `caused by` chain. Use only for errors that cannot echo input values."]
pub(crate) fn context<E>(message: impl Into<String>) -> impl FnOnce(E) -> Box<dyn Error>
where
    E: Into<Box<dyn Error>>,
{
    let message = message.into();
    move |source| chain(message.into(), source.into())
}

#[doc = r" Raise a typed error that keeps the failure which caused it as its source."]
pub(crate) fn caused_by<E, O>(outer: O) -> impl FnOnce(E) -> Box<dyn Error>
where
    E: Into<Box<dyn Error>>,
    O: Error + 'static,
{
    move |source| chain(Box::new(outer), source.into())
}

#[doc = r" Structured classification of a CLI failure for `clams.error.v1`."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ErrorClassification {
    pub(crate) code: &'static str,
    pub(crate) next_command: Option<&'static str>,
}

impl ErrorClassification {
    pub(super) const fn new(code: &'static str, next_command: Option<&'static str>) -> Self {
        Self { code, next_command }
    }
}

#[doc = r" Classifies a typed CLI, engine or storage error into a stable error code and optional recovery command."]
pub(crate) fn classify(error: &(dyn Error + 'static)) -> Option<ErrorClassification> {
    if error.is::<clap::Error>() {
        return Some(ErrorClassification::new("invalid_arguments", None));
    }
    if let Some(found) = classify_lookup_and_setup(error) {
        return Some(found);
    }
    if let Some(found) = classify_lots_and_journals(error) {
        return Some(found);
    }
    if let Some(found) = classify_plugin_and_license(error) {
        return Some(found);
    }
    if let Some(found) = classify_domain(error) {
        return Some(found);
    }
    if let Some(sync_error) = error.downcast_ref::<clams_engine::connections::ConnectionSyncError>()
    {
        return Some(classify_sync_error(*sync_error));
    }
    if let Some(storage) = error.downcast_ref::<clams_engine::api::StorageError>() {
        return Some(classify_storage(storage));
    }
    if error.is::<clams_rates::ModelError>() || error.is::<clams_rates::ParseError>() {
        return Some(ErrorClassification::new(
            "invalid_input",
            Some("clams rates sync --help"),
        ));
    }
    if error.is::<clams_engine::rates::RatesError>() {
        return Some(ErrorClassification::new(
            "rates_error",
            Some("clams rates sync --help"),
        ));
    }
    if let Some(update) = error.downcast_ref::<clams_engine::update::UpdateError>() {
        return Some(classify_update(update));
    }
    if error.is::<clams_engine::connections::LiquidDescriptorConnectionError>() {
        return Some(ErrorClassification::new(
            "invalid_input",
            Some("clams config connection add liquid-descriptor"),
        ));
    }
    if error.is::<std::io::Error>() {
        return Some(ErrorClassification::new("io_error", None));
    }
    None
}

fn classify_sync_error(
    error: clams_engine::connections::ConnectionSyncError,
) -> ErrorClassification {
    use clams_engine::connections::ConnectionSyncError;
    match error {
        ConnectionSyncError::RuntimeAccessRequired
        | ConnectionSyncError::InvalidMaterial
        | ConnectionSyncError::CredentialAuthority(_) => {
            ErrorClassification::new("credential_invalid", Some("clams connection update --help"))
        }
        ConnectionSyncError::AuthorizationRequired => ErrorClassification::new(
            "authorization_required",
            Some("clams connection authorize --help"),
        ),
        ConnectionSyncError::ProviderFailure(_) | ConnectionSyncError::OnchainSourceFailure => {
            ErrorClassification::new("provider_error", None)
        }
        ConnectionSyncError::PluginFailure(_) => ErrorClassification::new("plugin_error", None),
        ConnectionSyncError::InvalidRequest(_) | ConnectionSyncError::InvalidConfiguration => {
            ErrorClassification::new("invalid_input", None)
        }
        ConnectionSyncError::ResourceLimit { .. } => {
            ErrorClassification::new("limit_exceeded", None)
        }
        ConnectionSyncError::Storage => ErrorClassification::new("storage_error", None),
        ConnectionSyncError::ChainChanged => {
            ErrorClassification::new("chain_changed", Some("clams connection sync --full"))
        }
        ConnectionSyncError::StaleSource
        | ConnectionSyncError::InvalidEvidence(_)
        | ConnectionSyncError::Internal
        | _ => ErrorClassification::new("sync_error", None),
    }
}

fn classify_generation(error: &clams_engine::JournalGenerationError) -> ErrorClassification {
    match error {
        clams_engine::JournalGenerationError::Missing => {
            ErrorClassification::new("journals_missing", Some("clams journals process"))
        }
        clams_engine::JournalGenerationError::Stale | _ => {
            ErrorClassification::new("journals_stale", Some("clams journals process"))
        }
    }
}

fn classify_lookup_and_setup(error: &(dyn Error + 'static)) -> Option<ErrorClassification> {
    if let Some(generation) = error.downcast_ref::<clams_engine::JournalGenerationError>() {
        return Some(classify_generation(generation));
    }
    if let Some(account) = error.downcast_ref::<clams_engine::AccountLookupError>() {
        return Some(classify_account_lookup(account));
    }
    if error.is::<clams_engine::connections::UnregisteredBitcoinAsset>()
        || matches!(
            error.downcast_ref::<clams_engine::EngineError>(),
            Some(clams_engine::EngineError::Root(
                clams_engine::RootError::Missing(_)
            ))
        )
    {
        return Some(ErrorClassification::new(
            "book_missing",
            Some("clams setup"),
        ));
    }
    if error.is::<clams_engine::connections::SyncCredentialAuthorityError>() {
        return Some(ErrorClassification::new(
            "credential_invalid",
            Some("clams connection update --help"),
        ));
    }
    if matches!(
        error.downcast_ref::<clams_engine::connections::runtime_material::RuntimeMaterialError>(),
        Some(
            clams_engine::connections::runtime_material::RuntimeMaterialError::PairingJson(_)
                | clams_engine::connections::runtime_material::RuntimeMaterialError::PairingCredential(_)
        )
    ) {
        return Some(ErrorClassification::new(
            "invalid_input",
            Some("clams config connection add lnd --input lnc-pairing"),
        ));
    }
    None
}

fn classify_account_lookup(error: &clams_engine::AccountLookupError) -> ErrorClassification {
    match error {
        clams_engine::AccountLookupError::InvalidSelector(_) => {
            ErrorClassification::new("invalid_input", Some("clams chart list"))
        }
        clams_engine::AccountLookupError::NotFound(_) => {
            ErrorClassification::new("not_found", Some("clams chart list"))
        }
        clams_engine::AccountLookupError::Ambiguous { .. } => {
            ErrorClassification::new("ambiguous_selector", Some("clams chart list"))
        }
        clams_engine::AccountLookupError::Storage(storage) => classify_storage(storage),
        _ => ErrorClassification::new("error", Some("clams chart list")),
    }
}

fn classify_lots_and_journals(error: &(dyn Error + 'static)) -> Option<ErrorClassification> {
    if let Some(lots) = error.downcast_ref::<clams_engine::LotsError>() {
        return Some(classify_lots(lots));
    }
    if let Some(read) = error.downcast_ref::<clams_engine::JournalReadError>() {
        return Some(match read {
            clams_engine::JournalReadError::Selection(
                clams_engine::ProjectionError::Generation(generation),
            ) => classify_generation(generation),
            clams_engine::JournalReadError::Storage(storage) => classify_storage(storage),
            clams_engine::JournalReadError::Selection(_) | _ => {
                ErrorClassification::new("invalid_input", None)
            }
        });
    }
    if let Some(flows) = error.downcast_ref::<clams_engine::flows::FlowsReadError>() {
        return Some(match flows {
            clams_engine::flows::FlowsReadError::Cancelled => {
                ErrorClassification::new("cancelled", None)
            }
            clams_engine::flows::FlowsReadError::Projection(
                clams_engine::ProjectionError::Generation(generation),
            )
            | clams_engine::flows::FlowsReadError::Read(
                clams_engine::JournalReadError::Selection(
                    clams_engine::ProjectionError::Generation(generation),
                ),
            ) => classify_generation(generation),
            clams_engine::flows::FlowsReadError::Storage(storage)
            | clams_engine::flows::FlowsReadError::Read(clams_engine::JournalReadError::Storage(
                storage,
            )) => classify_storage(storage),
            clams_engine::flows::FlowsReadError::Projection(_)
            | clams_engine::flows::FlowsReadError::Read(_)
            | clams_engine::flows::FlowsReadError::Flow(_)
            | _ => ErrorClassification::new("report_error", None),
        });
    }
    None
}

fn classify_lots(lots: &clams_engine::LotsError) -> ErrorClassification {
    match lots {
        clams_engine::LotsError::Bitcoin(_) => {
            ErrorClassification::new("book_missing", Some("clams setup"))
        }
        clams_engine::LotsError::Projection(clams_engine::ProjectionError::Generation(
            generation,
        )) => classify_generation(generation),
        clams_engine::LotsError::Storage(storage) => classify_storage(storage),
        clams_engine::LotsError::Cancelled => ErrorClassification::new("cancelled", None),
        clams_engine::LotsError::Rates(_) => {
            ErrorClassification::new("rates_error", Some("clams rates sync"))
        }
        clams_engine::LotsError::Calendar(_)
        | clams_engine::LotsError::Identity(_)
        | clams_engine::LotsError::Amount(_)
        | clams_engine::LotsError::Policy(_)
        | clams_engine::LotsError::Custody { .. } => {
            ErrorClassification::new("invalid_input", None)
        }
        clams_engine::LotsError::Projection(_)
        | clams_engine::LotsError::Read(_)
        | clams_engine::LotsError::Fold(_)
        | clams_engine::LotsError::Lots(_)
        | clams_engine::LotsError::Coverage(_)
        | clams_engine::LotsError::Holdings(_)
        | clams_engine::LotsError::Ledger(_)
        | clams_engine::LotsError::Gains(_)
        | _ => ErrorClassification::new("report_error", None),
    }
}

fn classify_plugin_and_license(error: &(dyn Error + 'static)) -> Option<ErrorClassification> {
    use clams_engine::connections::PluginAuthorizationError;
    use clams_engine::plugins::{LicenseFetchError, PluginStoreError, ReportExportError};

    if matches!(
        error.downcast_ref::<PluginStoreError>(),
        Some(PluginStoreError::LicenseRequired { .. })
    ) || matches!(
        error.downcast_ref::<PluginAuthorizationError>(),
        Some(PluginAuthorizationError::Plugin(
            PluginStoreError::LicenseRequired { .. }
        ))
    ) {
        return Some(ErrorClassification::new(
            "license_required",
            Some("clams plugin license fetch --help"),
        ));
    }
    if let Some(auth) = error.downcast_ref::<PluginAuthorizationError>() {
        let code = match auth {
            PluginAuthorizationError::Denied { .. } => "authorization_denied",
            PluginAuthorizationError::TimedOut => "authorization_timed_out",
            PluginAuthorizationError::Connection(_)
            | PluginAuthorizationError::Plugin(_)
            | PluginAuthorizationError::Settings(_)
            | PluginAuthorizationError::CredentialMethod { .. }
            | PluginAuthorizationError::Failed(_)
            | PluginAuthorizationError::Cancelled
            | _ => "authorization_required",
        };
        return Some(ErrorClassification::new(
            code,
            Some("clams connection authorize --help"),
        ));
    }
    if let Some(fetch) = error.downcast_ref::<LicenseFetchError>() {
        let next = if matches!(fetch, LicenseFetchError::TimedOut) {
            "clams plugin license login --help"
        } else {
            "clams plugin license fetch --help"
        };
        return Some(ErrorClassification::new("license_error", Some(next)));
    }
    if error.is::<PluginStoreError>() {
        return Some(ErrorClassification::new(
            "plugin_error",
            Some("clams plugin list"),
        ));
    }
    if error.is::<ReportExportError>() {
        return Some(ErrorClassification::new(
            "plugin_error",
            Some("clams plugin get --help"),
        ));
    }
    None
}

fn classify_update(error: &clams_engine::update::UpdateError) -> ErrorClassification {
    use clams_engine::update::UpdateError;
    match error {
        UpdateError::InvalidVersion { .. }
        | UpdateError::InvalidReleaseUrl
        | UpdateError::InvalidReleaseKey => {
            ErrorClassification::new("invalid_input", Some("clams update --help"))
        }
        UpdateError::Cancelled => ErrorClassification::new("cancelled", None),
        UpdateError::AutomaticRollback { .. } => {
            ErrorClassification::new("rollback_rejected", Some("clams update --help"))
        }
        UpdateError::UnsupportedPlatform { .. }
        | UpdateError::Download { .. }
        | UpdateError::DownloadStatus { .. }
        | UpdateError::Redirect { .. }
        | UpdateError::Manifest { .. }
        | UpdateError::Signature { .. }
        | UpdateError::ChecksumMismatch { .. }
        | UpdateError::Archive { .. }
        | UpdateError::InstallPath { .. }
        | UpdateError::Io { .. }
        | _ => ErrorClassification::new("update_error", Some("clams update --help")),
    }
}
