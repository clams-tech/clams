#![doc = r" Credential file flags of connection add and configure: kind acceptance and bounded reads."]

use std::path::PathBuf;

use clams_engine::connections::{ConnectionCredentials, CredentialFile};
use clams_storage_sqlite::api::ConnectionKind;

use crate::{args::connection::credentials::CredentialArgs, storage::CliResult};

pub(super) const fn flag_name(file: CredentialFile) -> &'static str {
    match file {
        CredentialFile::Rune => "--rune-file",
        CredentialFile::Macaroon => "--macaroon-file",
        CredentialFile::LncPairing => "--lnc-pairing-file",
        CredentialFile::Password => "--password-file",
        CredentialFile::Ca => "--ca-file",
    }
}

pub(super) const fn supplied(args: &CredentialArgs, file: CredentialFile) -> Option<&PathBuf> {
    match file {
        CredentialFile::Rune => args.rune.as_ref(),
        CredentialFile::Macaroon => args.macaroon.as_ref(),
        CredentialFile::LncPairing => args.lnc_pairing.as_ref(),
        CredentialFile::Password => args.password.as_ref(),
        CredentialFile::Ca => args.ca.as_ref(),
    }
}

pub(super) const fn lnd_auth(
    transport: clams_storage_sqlite::api::catalogue::LndTransport,
) -> CredentialFile {
    use clams_storage_sqlite::api::catalogue::LndTransport;
    match transport {
        LndTransport::Lnc => CredentialFile::LncPairing,
        LndTransport::Grpc | LndTransport::Rest => CredentialFile::Macaroon,
    }
}

#[doc = r" Rejects the first credential flag a `kind` connection does not accept, naming the kinds"]
#[doc = r" that do."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the rejection before any file is read or anything is written."]
pub(in crate::connection) fn check(args: &CredentialArgs, kind: ConnectionKind) -> CliResult<()> {
    for file in CredentialFile::ALL {
        if supplied(args, file).is_some() && !file.kinds().contains(&kind) {
            return Err(super::not_accepted(flag_name(file), file.kinds(), kind));
        }
    }
    Ok(())
}

#[doc = r" Reads each supplied credential file within the byte bound a `kind` connection accepts."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error naming the flag of a file that cannot be read or is too large."]
pub(super) fn read(
    args: &CredentialArgs,
    kind: ConnectionKind,
) -> CliResult<ConnectionCredentials> {
    let read = |file: CredentialFile| -> CliResult<Option<Vec<u8>>> {
        supplied(args, file)
            .map(|path| {
                super::config_file::read_bytes(
                    path,
                    &format!("{} file", flag_name(file)),
                    file.maximum_bytes(kind),
                )
            })
            .transpose()
    };
    Ok(ConnectionCredentials {
        rune: read(CredentialFile::Rune)?,
        macaroon: read(CredentialFile::Macaroon)?,
        lnc_pairing: read(CredentialFile::LncPairing)?,
        password: read(CredentialFile::Password)?,
        ca: read(CredentialFile::Ca)?,
    })
}
