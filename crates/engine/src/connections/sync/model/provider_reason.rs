#![doc = "`SyncProviderReason`: closed credential-free reasons a provider operation failed."]

mod nwc;

use clams_nwc::relay::RelayConnectFailureKind;
use clams_source::nwc::RelayCallFailureKind;
use std::fmt;

#[doc = "Closed, credential-free step at which a provider operation failed.\n"]
#[doc = "Its display names the failing step and how to recover, without endpoints or provider text.\n"]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyncProviderReason {
    #[doc = "An onion endpoint requires an explicit SOCKS5 proxy setting."]
    TorProxyRequired,
    #[doc = "The NWC relay connection or wallet bootstrap failed at this step.\n"]
    NwcRelayConnect(RelayConnectFailureKind),
    #[doc = "An NWC list request failed on the relay at this step; nothing was stored.\n"]
    NwcRelayCall(RelayCallFailureKind),
    #[doc = "The named source could not be reached, or its connection failed mid-request.\n"]
    Unreachable {
        #[doc = "Stable source name, such as `Electrum server`.\n"]
        provider: &'static str,
    },
    #[doc = "The named TLS source presented a certificate that failed authentication."]
    TlsCertificate {
        #[doc = "Stable source name, such as `Electrum server`."]
        provider: &'static str,
    },
    #[doc = "The named source answered a request with a non-success HTTP status.\n"]
    HttpStatus {
        #[doc = "Stable source name, such as `Esplora server`.\n"]
        provider: &'static str,
        #[doc = "The HTTP status code it answered.\n"]
        status: u16,
    },
    #[doc = "The named source answered a request with an error.\n"]
    Rejected {
        #[doc = "Stable source name, such as `Electrum server`.\n"]
        provider: &'static str,
    },
    #[doc = "The named source returned a response that cannot be read.\n"]
    Unreadable {
        #[doc = "Stable source name, such as `Electrum server`.\n"]
        provider: &'static str,
    },
}

impl fmt::Display for SyncProviderReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::TorProxyRequired => formatter.write_str(
                "tor proxy required; configure it with settings set --tor-proxy HOST:PORT",
            ),
            Self::NwcRelayConnect(kind) => formatter.write_str(nwc::connect_reason(kind)),
            Self::NwcRelayCall(kind) => formatter.write_str(nwc::call_reason(kind)),
            Self::Unreachable { provider } => write!(
                formatter,
                "the {provider} could not be reached or dropped the connection; check its endpoint and the network, then sync again"
            ),
            Self::TlsCertificate { provider } => write!(
                formatter,
                "the {provider} TLS certificate was rejected; check the endpoint name and its CA, or accept a known replacement with onchain update --trust"
            ),
            Self::HttpStatus { provider, status } => write!(
                formatter,
                "the {provider} answered HTTP {status}; check its endpoint and credentials, or retry later if it is rate-limiting"
            ),
            Self::Rejected { provider } => write!(
                formatter,
                "the {provider} rejected a request; check that it serves the configured network, then sync again"
            ),
            Self::Unreadable { provider } => write!(
                formatter,
                "the {provider} returned a response that cannot be read; check that it serves the configured network, then sync again"
            ),
        }
    }
}

impl std::error::Error for SyncProviderReason {}
