#![doc = "LND client construction over REST, gRPC or LNC access."]

use super::LndConnectionError;
use clams_storage_sqlite::api::catalogue::LndConnectionConfiguration;

pub(super) type LndClientAccess = super::access::LndClientAccess;
pub(super) type LncClientAccess = super::access::LncClientAccess;

pub(super) fn client(
    settings: &LndConnectionConfiguration,
    macaroon: &[u8],
    ca_pem: Option<&[u8]>,
) -> Result<LndClientAccess, LndConnectionError> {
    super::access::LndClientAccess::prepare(settings, macaroon, ca_pem)
}

#[doc = r" Prepares bounded LNC gRPC access from runtime-only pairing credentials."]
pub(super) fn lnc_client(
    settings: &LndConnectionConfiguration,
    credentials: clams_lnd::grpc::LncPairingCredentials,
    ca_pem: Option<&[u8]>,
) -> Result<LncClientAccess, LndConnectionError> {
    super::access::LncClientAccess::prepare(settings, credentials, ca_pem)
}

#[doc = r" Rejects use from an async context, where the synchronous `step` could not"]
#[doc = r" drive the session's current-thread runtime."]
pub(super) fn ensure_sync_context() -> Result<(), LndConnectionError> {
    if tokio::runtime::Handle::try_current().is_ok() {
        return Err(LndConnectionError::NestedRuntime);
    }
    Ok(())
}

#[doc = r" Local, unconsumed client access for either a direct or an LNC transport."]
pub(super) enum ClientAccess {
    Direct(LndClientAccess),
    Lnc(LncClientAccess),
}

impl ClientAccess {
    pub(super) fn into_client(
        self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<super::LndSyncClient, LndConnectionError> {
        match self {
            Self::Direct(access) => access.into_client(proxy),
            Self::Lnc(access) => access.into_client(proxy),
        }
    }
}
