#![doc = "Maps chain-archive sync failures to generic codes, naming the failing provider step."]

use super::super::super::model::{ConnectionSyncError, SyncProviderReason};
use crate::connections::{
    bitcoind_sync::BitcoindSyncError, electrum_sync::ElectrumSyncError,
    esplora_sync::EsploraSyncError,
};

const ELECTRUM: &str = "Electrum server";
const ESPLORA: &str = "Esplora server";
const BITCOIND: &str = "Bitcoin Core node";

pub(in crate::connections::sync::onchain) const fn unreachable(
    provider: &'static str,
) -> ConnectionSyncError {
    ConnectionSyncError::ProviderFailure(Some(SyncProviderReason::Unreachable { provider }))
}

pub(in crate::connections::sync::onchain) const fn certificate(
    provider: &'static str,
) -> ConnectionSyncError {
    ConnectionSyncError::ProviderFailure(Some(SyncProviderReason::TlsCertificate { provider }))
}

pub(in crate::connections::sync::onchain) const fn http_status(
    provider: &'static str,
    status: u16,
) -> ConnectionSyncError {
    ConnectionSyncError::ProviderFailure(Some(SyncProviderReason::HttpStatus { provider, status }))
}

pub(in crate::connections::sync::onchain) const fn rejected(
    provider: &'static str,
) -> ConnectionSyncError {
    ConnectionSyncError::ProviderFailure(Some(SyncProviderReason::Rejected { provider }))
}

pub(in crate::connections::sync::onchain) const fn unreadable(
    provider: &'static str,
) -> ConnectionSyncError {
    ConnectionSyncError::ProviderFailure(Some(SyncProviderReason::Unreadable { provider }))
}

pub(in crate::connections::sync::onchain) fn limit(
    resource: &'static str,
    maximum: usize,
) -> ConnectionSyncError {
    ConnectionSyncError::ResourceLimit {
        resource,
        maximum: u64::try_from(maximum).unwrap_or(u64::MAX),
    }
}

pub(super) fn electrum(error: &ElectrumSyncError) -> ConnectionSyncError {
    let code = match error {
        ElectrumSyncError::Transport(clams_electrum::Error::CertificateRejected) => {
            certificate(ELECTRUM)
        }
        ElectrumSyncError::Transport(_) => unreachable(ELECTRUM),
        ElectrumSyncError::Rejected => rejected(ELECTRUM),
        ElectrumSyncError::Decode(_)
        | ElectrumSyncError::ResponseCount { .. }
        | ElectrumSyncError::Hex(_)
        | ElectrumSyncError::Json(_)
        | ElectrumSyncError::Transaction(_)
        | ElectrumSyncError::OutOfRange(_) => unreadable(ELECTRUM),
        ElectrumSyncError::Storage(_) => ConnectionSyncError::Storage,
        ElectrumSyncError::Derive(_) | ElectrumSyncError::InvalidLimits => {
            ConnectionSyncError::InvalidConfiguration
        }
    };
    crate::logging::sync_failure(code.code(), error);
    code
}

pub(super) fn esplora(error: &EsploraSyncError) -> ConnectionSyncError {
    let code = match error {
        EsploraSyncError::Transport(clams_esplora::Error::CertificateRejected) => {
            certificate(ESPLORA)
        }
        EsploraSyncError::Transport(_) => unreachable(ESPLORA),
        EsploraSyncError::Status { status } => http_status(ESPLORA, *status),
        EsploraSyncError::Decode(_)
        | EsploraSyncError::Unexpected
        | EsploraSyncError::MissingCoordinates
        | EsploraSyncError::OutOfRange(_) => unreadable(ESPLORA),
        EsploraSyncError::Derive(_) | EsploraSyncError::InvalidLimits => {
            ConnectionSyncError::InvalidConfiguration
        }
        EsploraSyncError::LimitExceeded {
            resource,
            limit: maximum,
            ..
        } => limit(resource, *maximum),
        EsploraSyncError::Storage(_) => ConnectionSyncError::Storage,
    };
    crate::logging::sync_failure(code.code(), error);
    code
}

pub(super) fn bitcoind(error: &BitcoindSyncError) -> ConnectionSyncError {
    let code = match error {
        BitcoindSyncError::Transport(_) => unreachable(BITCOIND),
        BitcoindSyncError::HttpStatus(status) => http_status(BITCOIND, *status),
        BitcoindSyncError::Rejected => rejected(BITCOIND),
        BitcoindSyncError::Decode(_) | BitcoindSyncError::OutOfRange(_) => unreadable(BITCOIND),
        BitcoindSyncError::LimitExceeded {
            resource,
            limit: maximum,
            ..
        } => limit(resource, *maximum),
        BitcoindSyncError::Storage(_) | BitcoindSyncError::Cursor => ConnectionSyncError::Storage,
        BitcoindSyncError::Derive(_) | BitcoindSyncError::Derivation => {
            ConnectionSyncError::InvalidConfiguration
        }
    };
    crate::logging::sync_failure(code.code(), error);
    code
}
