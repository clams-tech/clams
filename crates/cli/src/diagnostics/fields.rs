#![doc = r" Parsing of diagnostic span fields."]

use std::{error::Error, fmt, num::TryFromIntError};

use clams_diagnostics::{Operation, Outcome, Provider, Stage};
use tracing::{
    Metadata,
    field::{Field, Visit},
};

#[derive(Default)]
pub(super) struct ParsedFields {
    pub(super) seen: u16,
    pub(super) operation: Option<Operation>,
    pub(super) stage: Option<Stage>,
    pub(super) outcome: Option<Outcome>,
    pub(super) provider: Option<Provider>,
    pub(super) work_items: Option<u64>,
    pub(super) attempt: Option<u32>,
    rejection: Option<Rejection>,
}

#[doc = r" Why a span field was refused. Only the first refusal is kept."]
#[derive(Debug)]
enum Rejection {
    UnsupportedField,
    UnsupportedType,
    InvalidValue,
    OutOfRange(TryFromIntError),
}

impl fmt::Display for Rejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedField => formatter.write_str("unsupported diagnostic field"),
            Self::UnsupportedType => formatter.write_str("unsupported diagnostic field type"),
            Self::InvalidValue => formatter.write_str("invalid diagnostic field value"),
            Self::OutOfRange(error) => {
                write!(formatter, "diagnostic field out of range: {error}")
            }
        }
    }
}

impl Error for Rejection {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::OutOfRange(error) => Some(error),
            Self::UnsupportedField | Self::UnsupportedType | Self::InvalidValue => None,
        }
    }
}

pub(super) const OPERATION_FIELD: u16 = 1 << 0;
pub(super) const STAGE_FIELD: u16 = 1 << 1;
pub(super) const OUTCOME_FIELD: u16 = 1 << 2;
pub(super) const PROVIDER_FIELD: u16 = 1 << 3;
pub(super) const WORK_ITEMS_FIELD: u16 = 1 << 4;
pub(super) const ATTEMPT_FIELD: u16 = 1 << 5;

impl Visit for ParsedFields {
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.record_signed(field, value);
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.record_unsigned(field, value);
    }

    fn record_i128(&mut self, field: &Field, value: i128) {
        match u64::try_from(value) {
            Ok(value) => self.record_unsigned(field, value),
            Err(error) => self.reject(Rejection::OutOfRange(error)),
        }
    }

    fn record_u128(&mut self, field: &Field, value: u128) {
        match u64::try_from(value) {
            Ok(value) => self.record_unsigned(field, value),
            Err(error) => self.reject(Rejection::OutOfRange(error)),
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "operation" => {
                self.seen |= OPERATION_FIELD;
                self.operation = parse_operation(value);
                self.require(self.operation.is_some());
            }
            "stage" => {
                self.seen |= STAGE_FIELD;
                self.stage = parse_stage(value);
                self.require(self.stage.is_some());
            }
            "outcome_class" => {
                self.seen |= OUTCOME_FIELD;
                self.outcome = parse_outcome(value);
                self.require(self.outcome.is_some());
            }
            "provider" => {
                self.seen |= PROVIDER_FIELD;
                self.provider = parse_provider(value);
                self.require(self.provider.is_some());
            }
            _ => self.reject(Rejection::UnsupportedField),
        }
    }

    fn record_f64(&mut self, _field: &Field, _value: f64) {
        self.reject(Rejection::UnsupportedType);
    }

    fn record_bool(&mut self, _field: &Field, _value: bool) {
        self.reject(Rejection::UnsupportedType);
    }

    fn record_bytes(&mut self, _field: &Field, _value: &[u8]) {
        self.reject(Rejection::UnsupportedType);
    }

    fn record_error(&mut self, _field: &Field, _value: &(dyn Error + 'static)) {
        self.reject(Rejection::UnsupportedType);
    }

    fn record_debug(&mut self, _field: &Field, _value: &dyn fmt::Debug) {
        self.reject(Rejection::UnsupportedType);
    }
}

impl ParsedFields {
    pub(super) fn is_invalid(&self) -> bool {
        self.rejection.is_some()
    }

    fn record_signed(&mut self, field: &Field, value: i64) {
        match u64::try_from(value) {
            Ok(value) => self.record_unsigned(field, value),
            Err(error) => self.reject(Rejection::OutOfRange(error)),
        }
    }

    fn record_unsigned(&mut self, field: &Field, value: u64) {
        match field.name() {
            "work_items" => {
                self.seen |= WORK_ITEMS_FIELD;
                self.work_items = Some(value);
            }
            "attempt" => {
                self.seen |= ATTEMPT_FIELD;
                match u32::try_from(value) {
                    Ok(attempt) if attempt > 0 => self.attempt = Some(attempt),
                    Ok(_) => self.reject(Rejection::InvalidValue),
                    Err(error) => self.reject(Rejection::OutOfRange(error)),
                }
            }
            _ => self.reject(Rejection::UnsupportedField),
        }
    }

    fn reject(&mut self, rejection: Rejection) {
        self.rejection.get_or_insert(rejection);
    }

    fn require(&mut self, valid: bool) {
        if !valid {
            self.reject(Rejection::InvalidValue);
        }
    }
}

pub(super) fn accepts_metadata(metadata: &Metadata<'_>) -> bool {
    metadata.is_span()
        && metadata.target() == "clams::diagnostics"
        && metadata.module_path().is_some_and(is_first_party_module)
}

fn is_first_party_module(module_path: &str) -> bool {
    ["clams_cli", "clams_engine", "clams_storage_sqlite"]
        .into_iter()
        .any(|root| {
            module_path
                .strip_prefix(root)
                .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with("::"))
        })
}

pub(super) fn valid_metadata_fields(metadata: &Metadata<'_>) -> bool {
    let mut operation = false;
    let mut stage = false;
    let mut outcome = false;
    for field in metadata.fields() {
        match field.name() {
            "operation" => operation = true,
            "stage" => stage = true,
            "outcome_class" => outcome = true,
            "provider" | "work_items" | "attempt" => {}
            _ => return false,
        }
    }
    operation && stage && outcome
}

pub(super) fn valid_optional_fields(
    operation: Operation,
    stage: Stage,
    parsed: &ParsedFields,
) -> bool {
    (parsed.provider.is_none()
        || (operation == Operation::ProviderFetch && stage == Stage::Acquire))
        && (parsed.attempt.is_none()
            || ((operation == Operation::ProviderFetch && stage == Stage::Acquire)
                || (operation == Operation::Ingest && stage == Stage::Retry)))
}

fn parse_operation(value: &str) -> Option<Operation> {
    match value {
        "cli_command" => Some(Operation::CliCommand),
        "connection_sync" => Some(Operation::ConnectionSync),
        "provider_fetch" => Some(Operation::ProviderFetch),
        "ingest" => Some(Operation::Ingest),
        "sqlite_commit" => Some(Operation::SqliteCommit),
        _ => None,
    }
}

fn parse_stage(value: &str) -> Option<Stage> {
    match value {
        "dispatch" => Some(Stage::Dispatch),
        "acquire" => Some(Stage::Acquire),
        "decode" => Some(Stage::Decode),
        "prepare" => Some(Stage::Prepare),
        "commit" => Some(Stage::Commit),
        "retry" => Some(Stage::Retry),
        "wait" => Some(Stage::Wait),
        _ => None,
    }
}

fn parse_outcome(value: &str) -> Option<Outcome> {
    match value {
        "succeeded" => Some(Outcome::Succeeded),
        "partial" => Some(Outcome::Partial),
        "failed" => Some(Outcome::Failed),
        "cancelled" => Some(Outcome::Cancelled),
        "incomplete" => Some(Outcome::Incomplete),
        _ => None,
    }
}

pub(super) fn parse_provider(value: &str) -> Option<Provider> {
    match value {
        "esplora" => Some(Provider::Esplora),
        "electrum" => Some(Provider::Electrum),
        "bitcoin_rpc" => Some(Provider::BitcoinRpc),
        _ => None,
    }
}
