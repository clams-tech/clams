#![doc = "Bounded single-read capture of explicit and application-managed connection credentials."]

use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
};

use clams_ledger::ConnectionId;

use super::model::ConnectionSyncError;
use crate::connections::runtime_material::{
    MAX_CORE_LN_RUNE_FILE_BYTES, MAX_LNC_PAIRING_FILE_BYTES, MAX_NWC_CLIENT_SECRET_FILE_BYTES,
    MAX_PHOENIXD_PASSWORD_FILE_BYTES,
};

#[doc = " One closed owning input role collected after selected configurations validate."]
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum RuntimeMaterialRole {
    CoreLnRune,
    CoreLnCa,
    LndMacaroon,
    LndCa,
    LncPairing,
    LncCa,
    NwcClientSecret,
    NwcAdditionalRoot,
    PhoenixdPassword,
    PhoenixdCa,
    RpcCookie,
    LiquidViewing,
}

impl RuntimeMaterialRole {
    const fn maximum_bytes(self) -> usize {
        match self {
            Self::CoreLnRune => MAX_CORE_LN_RUNE_FILE_BYTES,
            Self::CoreLnCa => clams_cln::MAX_CLN_TLS_PEM_BYTES,
            Self::LndMacaroon => clams_lnd::MAX_LND_MACAROON_BYTES,
            Self::LndCa | Self::LncCa => clams_lnd::MAX_LND_TLS_PEM_BYTES,
            Self::LncPairing => MAX_LNC_PAIRING_FILE_BYTES,
            Self::NwcClientSecret => MAX_NWC_CLIENT_SECRET_FILE_BYTES,
            Self::NwcAdditionalRoot => clams_nwc::relay::MAX_ADDITIONAL_ROOT_PEM_BYTES,
            Self::PhoenixdPassword => MAX_PHOENIXD_PASSWORD_FILE_BYTES,
            Self::PhoenixdCa => clams_phoenixd::MAX_TLS_PEM_BYTES,
            Self::RpcCookie => clams_bitcoind::MAX_RPC_COOKIE_BYTES,
            Self::LiquidViewing => {
                clams_storage_sqlite::api::catalogue::MAX_CONNECTION_SETTINGS_BYTES
            }
        }
    }
}

#[doc = " One selected role and its path, before capture."]
pub(crate) struct MaterialOccurrence {
    pub(crate) connection_id: ConnectionId,
    pub(crate) role: RuntimeMaterialRole,
    pub(crate) path: PathBuf,
}

#[doc = " Fixed failures that never retain a path, parser message, or file contents."]
#[derive(Eq, PartialEq)]
pub(crate) enum MaterialCaptureError {
    InvalidBase,
    DuplicateRole,
    FileMissing,
    FileRead,
    FileTooLarge,
}

impl From<std::num::TryFromIntError> for MaterialCaptureError {
    fn from(_overflow: std::num::TryFromIntError) -> Self {
        Self::FileTooLarge
    }
}

pub(super) const fn map_error(error: &MaterialCaptureError) -> ConnectionSyncError {
    match error {
        MaterialCaptureError::InvalidBase
        | MaterialCaptureError::DuplicateRole
        | MaterialCaptureError::FileMissing
        | MaterialCaptureError::FileRead
        | MaterialCaptureError::FileTooLarge => ConnectionSyncError::InvalidMaterial,
    }
}

impl std::fmt::Debug for MaterialCaptureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MaterialCaptureError(<redacted>)")
    }
}

impl std::fmt::Display for MaterialCaptureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidBase => "connection sync material base must be absolute",
            Self::DuplicateRole => "connection sync material contains a duplicate role",
            Self::FileMissing => "connection sync material file is missing",
            Self::FileRead => "connection sync material could not be read",
            Self::FileTooLarge => "connection sync material exceeds its owning byte limit",
        })
    }
}

impl std::error::Error for MaterialCaptureError {}

#[doc = " Runtime-only single-read cache, discarded after owning access construction."]
pub(crate) struct CapturedRuntimeMaterials {
    files: BTreeMap<PathBuf, Box<[u8]>>,
    roles: BTreeMap<(ConnectionId, RuntimeMaterialRole), PathBuf>,
    remembered: BTreeMap<(ConnectionId, RuntimeMaterialRole), Box<[u8]>>,
}

impl CapturedRuntimeMaterials {
    #[doc = " Borrows the one captured byte buffer selected for this connection role."]
    pub(crate) fn bytes(
        &self,
        connection_id: ConnectionId,
        role: RuntimeMaterialRole,
    ) -> Option<&[u8]> {
        self.roles
            .get(&(connection_id, role))
            .and_then(|path| self.files.get(path))
            .or_else(|| self.remembered.get(&(connection_id, role)))
            .map(Box::as_ref)
    }

    pub(in crate::connections::sync) fn remember(
        &mut self,
        connection_id: ConnectionId,
        role: RuntimeMaterialRole,
        bytes: &[u8],
    ) -> Result<(), MaterialCaptureError> {
        let key = (connection_id, role);
        if self
            .roles
            .get(&key)
            .is_some_and(|path| self.files.contains_key(path))
        {
            return Ok(());
        }
        if bytes.len() > role.maximum_bytes() {
            return Err(MaterialCaptureError::FileTooLarge);
        }
        self.remembered.insert(key, bytes.into());
        Ok(())
    }
}

#[doc = " Captures each normalized path once using the strictest selected role bound."]
pub(crate) fn capture(
    occurrences: &[MaterialOccurrence],
    base: &Path,
) -> Result<CapturedRuntimeMaterials, MaterialCaptureError> {
    capture_with_reader(occurrences, base, false, read_bounded)
}

pub(in crate::connections::sync) fn capture_managed(
    occurrences: &[MaterialOccurrence],
    base: &Path,
) -> Result<CapturedRuntimeMaterials, MaterialCaptureError> {
    capture_with_reader(occurrences, base, true, read_bounded)
}

fn capture_with_reader(
    occurrences: &[MaterialOccurrence],
    base: &Path,
    allow_missing_rpc: bool,
    mut read: impl FnMut(&Path, usize) -> Result<Vec<u8>, MaterialCaptureError>,
) -> Result<CapturedRuntimeMaterials, MaterialCaptureError> {
    if !base.is_absolute() {
        return Err(MaterialCaptureError::InvalidBase);
    }
    let mut roles = BTreeMap::new();
    let mut strictest_caps = BTreeMap::<PathBuf, usize>::new();
    for occurrence in occurrences {
        let path = normalize_absolute(base, &occurrence.path)?;
        if roles
            .insert((occurrence.connection_id, occurrence.role), path.clone())
            .is_some()
        {
            return Err(MaterialCaptureError::DuplicateRole);
        }
        let maximum = occurrence.role.maximum_bytes();
        strictest_caps
            .entry(path)
            .and_modify(|selected| *selected = (*selected).min(maximum))
            .or_insert(maximum);
    }

    let mut files = BTreeMap::new();
    for (path, maximum) in strictest_caps {
        let bytes = match read(&path, maximum) {
            Ok(bytes) => bytes,
            Err(MaterialCaptureError::FileMissing)
                if allow_missing_rpc && cookie_only(&roles, &path) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        };
        if bytes.len() > maximum {
            return Err(MaterialCaptureError::FileTooLarge);
        }
        files.insert(path, bytes.into_boxed_slice());
    }

    Ok(CapturedRuntimeMaterials {
        files,
        roles,
        remembered: BTreeMap::new(),
    })
}

fn cookie_only(
    roles: &BTreeMap<(ConnectionId, RuntimeMaterialRole), PathBuf>,
    path: &Path,
) -> bool {
    roles
        .iter()
        .filter(|(_, selected)| *selected == path)
        .all(|(key, _)| key.1 == RuntimeMaterialRole::RpcCookie)
}

fn normalize_absolute(base: &Path, path: &Path) -> Result<PathBuf, MaterialCaptureError> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    if !joined.is_absolute() {
        return Err(MaterialCaptureError::InvalidBase);
    }
    let mut normalized = PathBuf::new();
    for component in joined.components() {
        if component != Component::CurDir {
            normalized.push(component.as_os_str());
        }
    }
    if normalized.is_absolute() {
        Ok(normalized)
    } else {
        Err(MaterialCaptureError::InvalidBase)
    }
}

fn read_bounded(path: &Path, maximum: usize) -> Result<Vec<u8>, MaterialCaptureError> {
    let limit = u64::try_from(
        maximum
            .checked_add(1)
            .ok_or(MaterialCaptureError::FileTooLarge)?,
    )?;
    let file = File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            MaterialCaptureError::FileMissing
        } else {
            MaterialCaptureError::FileRead
        }
    })?;
    let mut bytes = Vec::new();
    file.take(limit)
        .read_to_end(&mut bytes)
        .or(Err(MaterialCaptureError::FileRead))?;
    if bytes.len() > maximum {
        return Err(MaterialCaptureError::FileTooLarge);
    }
    Ok(bytes)
}

