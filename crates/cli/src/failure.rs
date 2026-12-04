#![doc = r" CLI failure chain formatting and error context."]

use std::error::Error;
use std::fmt;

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

#[doc = r" Maps engine and domain errors that no longer embed CLI syntax to an actionable command hint."]
pub(crate) fn recovery_hint(error: &(dyn Error + 'static)) -> Option<&'static str> {
    if let Some(hint) = lookup_and_setup_hint(error) {
        return Some(hint);
    }
    if let Some(hint) = plugin_and_license_hint(error) {
        return Some(hint);
    }
    if let Some(storage) = error.downcast_ref::<clams_engine::api::StorageError>() {
        return storage_hint(storage);
    }
    None
}

fn lookup_and_setup_hint(error: &(dyn Error + 'static)) -> Option<&'static str> {
    if error.is::<clams_engine::JournalGenerationError>() {
        return Some("clams journals process");
    }
    if error.is::<clams_engine::AccountLookupError>() {
        return Some("clams chart list");
    }
    if error.is::<clams_engine::connections::UnregisteredBitcoinAsset>()
        || matches!(
            error.downcast_ref::<clams_engine::EngineError>(),
            Some(clams_engine::EngineError::Root(
                clams_engine::RootError::Missing(_)
            ))
        )
    {
        return Some("clams setup --help");
    }
    if error.is::<clams_engine::connections::SyncCredentialAuthorityError>() {
        return Some("clams connection update --help");
    }
    if matches!(
        error.downcast_ref::<clams_engine::connections::runtime_material::RuntimeMaterialError>(),
        Some(
            clams_engine::connections::runtime_material::RuntimeMaterialError::PairingJson(_)
                | clams_engine::connections::runtime_material::RuntimeMaterialError::PairingCredential(_)
        )
    ) {
        return Some("clams config connection add lnd --input lnc-pairing");
    }
    if let Some(lots) = error.downcast_ref::<clams_engine::LotsError>() {
        return match lots {
            clams_engine::LotsError::Bitcoin(_) => Some("clams setup --help"),
            clams_engine::LotsError::Projection(clams_engine::ProjectionError::Generation(_)) => {
                Some("clams journals process")
            }
            clams_engine::LotsError::Storage(storage) => storage_hint(storage),
            clams_engine::LotsError::Cancelled
            | clams_engine::LotsError::Calendar(_)
            | clams_engine::LotsError::Identity(_)
            | clams_engine::LotsError::Rates(_)
            | clams_engine::LotsError::Projection(_)
            | clams_engine::LotsError::Read(_)
            | clams_engine::LotsError::Fold(_)
            | clams_engine::LotsError::Lots(_)
            | clams_engine::LotsError::Coverage(_)
            | clams_engine::LotsError::Amount(_)
            | clams_engine::LotsError::Holdings(_)
            | clams_engine::LotsError::Policy(_)
            | clams_engine::LotsError::Ledger(_)
            | clams_engine::LotsError::Gains(_)
            | clams_engine::LotsError::Custody { .. }
            | _ => None,
        };
    }
    if let Some(read) = error.downcast_ref::<clams_engine::JournalReadError>() {
        return match read {
            clams_engine::JournalReadError::Selection(
                clams_engine::ProjectionError::Generation(_),
            ) => Some("clams journals process"),
            clams_engine::JournalReadError::Storage(storage) => storage_hint(storage),
            clams_engine::JournalReadError::Selection(_) | _ => None,
        };
    }
    None
}

fn plugin_and_license_hint(error: &(dyn Error + 'static)) -> Option<&'static str> {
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
        return Some("clams plugin license fetch --help");
    }
    if error.is::<PluginAuthorizationError>() {
        return Some("clams connection authorize --help");
    }
    if let Some(fetch) = error.downcast_ref::<LicenseFetchError>() {
        return Some(if matches!(fetch, LicenseFetchError::TimedOut) {
            "clams plugin license login --help"
        } else {
            "clams plugin license fetch --help"
        });
    }
    if error.is::<PluginStoreError>() {
        return Some("clams plugin list");
    }
    if error.is::<ReportExportError>() {
        return Some("clams plugin get --help");
    }
    None
}

fn storage_hint(error: &clams_engine::api::StorageError) -> Option<&'static str> {
    use clams_engine::api::StorageError;

    if let StorageError::MissingDependency(msg) = error
        && msg.contains("connection is not registered")
    {
        return Some("clams connection list");
    }
    if let StorageError::InvalidInput(msg) = error {
        return storage_input_hint(msg);
    }
    None
}

fn storage_input_hint(msg: &str) -> Option<&'static str> {
    if msg.contains("is not registered with native-fiat valuation")
        || msg.contains("fiat basis asset")
        || msg.contains("selected fiat currency")
    {
        return Some("clams asset add --help");
    }
    if msg.contains("registered BTC asset") || msg.contains("native BTC") {
        return Some("clams asset get BTC");
    }
    if msg.contains("Bitcoin is not registered") {
        return Some("clams setup --help");
    }
    if msg.contains("connection is not registered") {
        return Some("clams connection list");
    }
    if msg.contains("is not a remedy this issue offers") {
        return Some("clams journals issues resolve --help");
    }
    if msg.contains("transaction cursor must be HEIGHT:TXID") {
        return Some("clams connection records list --help");
    }
    if msg.contains("multiple source networks are present") {
        return Some("clams journals list");
    }
    None
}
