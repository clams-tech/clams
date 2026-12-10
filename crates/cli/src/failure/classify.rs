#![doc = "Headline and storage-error classification helpers for structured `clams.error.v1` failures."]

use std::error::Error;

use super::ErrorClassification;

#[doc = "Fallback classification for untyped CLI string errors based on the headline message."]
pub(crate) fn classify_headline(headline: &str) -> ErrorClassification {
    if headline.contains("does not have the supported read-only authority")
        || headline.contains("macaroon is not read-only")
    {
        return ErrorClassification::new(
            "credential_invalid",
            Some("clams connection update --help"),
        );
    }
    if headline.contains("requires --yes") {
        return ErrorClassification::new("confirmation_required", None);
    }
    if headline.contains("was not confirmed") || headline.contains("cancelled") {
        return ErrorClassification::new("cancelled", None);
    }
    if headline.contains("cursor") {
        return ErrorClassification::new("cursor_invalid", None);
    }
    if let Some(found) = classify_lookup_headline(headline) {
        return found;
    }
    if headline.contains("exceeds the") || headline.contains("display limit") {
        return ErrorClassification::new("limit_exceeded", None);
    }
    if headline.contains("CLAMS_LOG") {
        return ErrorClassification::new("invalid_arguments", None);
    }
    if let Some(msg) = headline.strip_prefix("invalid storage input: ") {
        return classify_storage_input(msg);
    }
    if let Some(found) = classify_input_headline(headline) {
        return found;
    }
    ErrorClassification::new("error", None)
}

fn classify_lookup_headline(headline: &str) -> Option<ErrorClassification> {
    if headline.contains("duplicate semantic key")
        || headline.contains("already exists under the same parent")
    {
        return Some(ErrorClassification::new(
            "conflict",
            Some("clams chart list"),
        ));
    }
    if headline.contains("ambiguous") {
        return Some(ErrorClassification::new("ambiguous_selector", None));
    }
    if headline.contains("no book at the data root") {
        return Some(ErrorClassification::new(
            "book_missing",
            Some("clams setup"),
        ));
    }
    if headline.contains("not found") || headline.contains("does not exist") {
        return Some(ErrorClassification::new("not_found", None));
    }
    None
}

fn classify_input_headline(headline: &str) -> Option<ErrorClassification> {
    if headline.contains("onchain source id must be a UUID") {
        return Some(ErrorClassification::new(
            "invalid_input",
            Some("clams onchain list"),
        ));
    }
    if headline.contains("Liquid descriptor connection configuration is invalid") {
        return Some(ErrorClassification::new(
            "invalid_input",
            Some("clams config connection add liquid-descriptor"),
        ));
    }
    if headline.contains("configuration is invalid")
        || headline.contains("must be a non-negative plain decimal")
        || headline.contains("must not be negative")
        || headline.starts_with("invalid ")
        || headline.starts_with("missing ")
        || headline.starts_with("supply ")
        || headline.starts_with("pass ")
        || headline.starts_with("cannot ")
        || headline.starts_with("unsupported ")
        || headline.contains("requires --")
        || headline.contains("expected ")
    {
        return Some(ErrorClassification::new("invalid_input", None));
    }
    None
}

pub(super) fn classify_storage(error: &clams_engine::api::StorageError) -> ErrorClassification {
    use clams_engine::api::StorageError;

    match error {
        StorageError::Conflict { .. } => ErrorClassification::new("conflict", None),
        StorageError::Busy { .. } => ErrorClassification::new("storage_busy", None),
        StorageError::ConnectionLabelTaken { .. } => {
            ErrorClassification::new("conflict", Some("clams connection list"))
        }
        StorageError::AccountLabelTaken { .. } => {
            ErrorClassification::new("conflict", Some("clams chart list"))
        }
        StorageError::AssetInUse { .. } => {
            ErrorClassification::new("conflict", Some("clams asset list"))
        }
        StorageError::StatementArchiveNotRollbackable { .. } => {
            ErrorClassification::new("invalid_input", Some("clams connection delete --help"))
        }
        StorageError::StatementArchiveNotNewest { .. } => {
            ErrorClassification::new("conflict", Some("clams connection imports list"))
        }
        StorageError::InvalidCursor { .. } => ErrorClassification::new("cursor_invalid", None),
        StorageError::LimitExceeded { .. } => ErrorClassification::new("limit_exceeded", None),
        StorageError::InvalidInput(msg) => classify_storage_input(msg),
        StorageError::MissingDependency(msg) => {
            let next = msg
                .contains("connection is not registered")
                .then_some("clams connection list");
            ErrorClassification::new("not_found", next)
        }
        StorageError::UnsupportedFormat { .. } => {
            ErrorClassification::new("unsupported_format", None)
        }
        StorageError::Corruption(_) | StorageError::Backend { .. } | _ => {
            ErrorClassification::new("storage_error", None)
        }
    }
}

fn classify_storage_input(msg: &str) -> ErrorClassification {
    if msg.contains("Bitcoin is not registered") {
        return ErrorClassification::new("book_missing", Some("clams setup"));
    }
    let next = storage_input_hint(msg);
    ErrorClassification::new("invalid_input", next)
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

#[doc = "Classifies typed engine domain errors that were not caught by earlier matchers."]
pub(super) fn classify_domain(error: &(dyn Error + 'static)) -> Option<ErrorClassification> {
    if let Some(chart) = error.downcast_ref::<clams_engine::ChartEditError>() {
        return Some(classify_chart_edit(chart));
    }
    if let Some(asset) = error.downcast_ref::<clams_engine::AssetRegistrationError>() {
        return Some(classify_asset_registration(asset));
    }
    if let Some(proj) = error.downcast_ref::<clams_engine::ProjectionError>() {
        return Some(classify_projection(proj));
    }
    if let Some(report) = classify_report_errors(error) {
        return Some(report);
    }
    if error.is::<clams_engine::CatalogueWriteError>() || error.is::<clams_engine::LiquidCsvError>()
    {
        return Some(ErrorClassification::new("invalid_input", None));
    }
    None
}

fn classify_report_errors(error: &(dyn Error + 'static)) -> Option<ErrorClassification> {
    if let Some(bs) = error.downcast_ref::<clams_engine::balance_sheet::BalanceSheetReadError>() {
        return Some(match bs {
            clams_engine::balance_sheet::BalanceSheetReadError::Cancelled => {
                ErrorClassification::new("cancelled", None)
            }
            clams_engine::balance_sheet::BalanceSheetReadError::Projection(proj) => {
                classify_projection(proj)
            }
            clams_engine::balance_sheet::BalanceSheetReadError::Storage(storage) => {
                classify_storage(storage)
            }
            clams_engine::balance_sheet::BalanceSheetReadError::Read(_)
            | clams_engine::balance_sheet::BalanceSheetReadError::Balance(_)
            | clams_engine::balance_sheet::BalanceSheetReadError::Report(_)
            | _ => ErrorClassification::new("report_error", None),
        });
    }
    if let Some(bh) = error.downcast_ref::<clams_engine::balance_history::BalanceHistoryReadError>()
    {
        return Some(match bh {
            clams_engine::balance_history::BalanceHistoryReadError::Cancelled => {
                ErrorClassification::new("cancelled", None)
            }
            clams_engine::balance_history::BalanceHistoryReadError::Projection(proj) => {
                classify_projection(proj)
            }
            clams_engine::balance_history::BalanceHistoryReadError::Storage(storage) => {
                classify_storage(storage)
            }
            clams_engine::balance_history::BalanceHistoryReadError::Calendar(_) => {
                ErrorClassification::new("invalid_input", None)
            }
            clams_engine::balance_history::BalanceHistoryReadError::Read(_)
            | clams_engine::balance_history::BalanceHistoryReadError::History(_)
            | _ => ErrorClassification::new("report_error", None),
        });
    }
    if let Some(je) = error.downcast_ref::<clams_engine::journal_entries::JournalEntriesReadError>()
    {
        return Some(match je {
            clams_engine::journal_entries::JournalEntriesReadError::Cancelled => {
                ErrorClassification::new("cancelled", None)
            }
            clams_engine::journal_entries::JournalEntriesReadError::Projection(proj) => {
                classify_projection(proj)
            }
            clams_engine::journal_entries::JournalEntriesReadError::Storage(storage) => {
                classify_storage(storage)
            }
            clams_engine::journal_entries::JournalEntriesReadError::Limit { .. }
            | clams_engine::journal_entries::JournalEntriesReadError::Read(_)
            | clams_engine::journal_entries::JournalEntriesReadError::Report(_)
            | clams_engine::journal_entries::JournalEntriesReadError::Csv(_)
            | clams_engine::journal_entries::JournalEntriesReadError::Io { .. }
            | _ => ErrorClassification::new("report_error", None),
        });
    }
    None
}

fn classify_chart_edit(error: &clams_engine::ChartEditError) -> ErrorClassification {
    use clams_engine::ChartEditError;
    match error {
        ChartEditError::UnknownAccount(_) => {
            ErrorClassification::new("not_found", Some("clams chart list"))
        }
        ChartEditError::AccountExists(_)
        | ChartEditError::AccountRetired(_)
        | ChartEditError::AccountInPolicy { .. } => {
            ErrorClassification::new("conflict", Some("clams chart list"))
        }
        ChartEditError::Storage(storage) => classify_storage(storage),
        ChartEditError::InvalidKey(_)
        | ChartEditError::InvalidLabel(_)
        | ChartEditError::InvalidChart(_)
        | ChartEditError::SystemAccountRetained(_)
        | ChartEditError::RootAccountRetained(_)
        | ChartEditError::NotRetired(_)
        | ChartEditError::NotCustom(_)
        | ChartEditError::ParentRetired { .. }
        | ChartEditError::HasChildren(_)
        | _ => ErrorClassification::new("invalid_input", Some("clams chart list")),
    }
}

fn classify_asset_registration(
    error: &clams_engine::AssetRegistrationError,
) -> ErrorClassification {
    use clams_engine::AssetRegistrationError;
    match error {
        AssetRegistrationError::Conflict(_) => {
            ErrorClassification::new("conflict", Some("clams asset list"))
        }
        AssetRegistrationError::Storage(storage) => classify_storage(storage),
        AssetRegistrationError::Write(_) | _ => {
            ErrorClassification::new("invalid_input", Some("clams asset list"))
        }
    }
}

fn classify_projection(error: &clams_engine::ProjectionError) -> ErrorClassification {
    match error {
        clams_engine::ProjectionError::Generation(
            clams_engine::JournalGenerationError::Missing,
        ) => ErrorClassification::new("journals_missing", Some("clams journals process")),
        clams_engine::ProjectionError::Generation(_) => {
            ErrorClassification::new("journals_stale", Some("clams journals process"))
        }
        clams_engine::ProjectionError::Cancelled { .. } => {
            ErrorClassification::new("cancelled", None)
        }
        clams_engine::ProjectionError::InvalidRequest(_)
        | clams_engine::ProjectionError::InvalidRequestCause { .. } => {
            ErrorClassification::new("invalid_input", None)
        }
        clams_engine::ProjectionError::Artifact(_)
        | clams_engine::ProjectionError::Json(_)
        | clams_engine::ProjectionError::SourceStorage(_)
        | clams_engine::ProjectionError::UnregisteredAsset(_)
        | clams_engine::ProjectionError::StandardRules(_)
        | clams_engine::ProjectionError::OfflineDecode(_)
        | clams_engine::ProjectionError::Report(_)
        | clams_engine::ProjectionError::Csv(_)
        | clams_engine::ProjectionError::Io { .. }
        | clams_engine::ProjectionError::Caused { .. }
        | _ => ErrorClassification::new("projection_error", Some("clams journals process")),
    }
}
