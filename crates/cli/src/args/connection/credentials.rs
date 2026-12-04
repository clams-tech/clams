#![doc = r" Credential file arguments shared by connection add and connection update."]

use super::{Args, PathBuf};

#[derive(Args, Default)]
pub(crate) struct CredentialArgs {
    #[doc = r" core-ln: file containing one read-only Core Lightning rune allowing every method Clams calls."]
    #[arg(long = "rune-file", value_name = "FILE")]
    pub rune: Option<PathBuf>,
    #[doc = r" lnd: read-only REST/gRPC macaroon authorizing every method Clams calls."]
    #[arg(
        long = "macaroon-file",
        value_name = "FILE",
        conflicts_with = "lnc_pairing"
    )]
    pub macaroon: Option<PathBuf>,
    #[doc = r" lnd: LNC pairing JSON, used instead of a macaroon file. Run clams config connection add lnd --input lnc-pairing for fields and an example."]
    #[arg(long = "lnc-pairing-file", value_name = "FILE")]
    pub lnc_pairing: Option<PathBuf>,
    #[doc = r" phoenixd: limited-access password file. Surrounding whitespace is trimmed."]
    #[arg(long = "password-file", value_name = "FILE")]
    pub password: Option<PathBuf>,
    #[doc = r" core-ln, lnd, nwc, phoenixd, plugin: optional PEM CA for the provider's TLS endpoint."]
    #[arg(long = "ca-file", value_name = "FILE")]
    pub ca: Option<PathBuf>,
}
