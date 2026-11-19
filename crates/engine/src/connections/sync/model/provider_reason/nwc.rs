#![doc = "Recovery guidance for each closed NWC relay connect and call failure step."]

use clams_nwc::relay::RelayConnectFailureKind;
use clams_source::nwc::RelayCallFailureKind;

const NIP42: &str =
    "the NWC relay requires NIP-42 authentication, which Clams does not support; use another relay";

pub(super) const fn connect_reason(kind: RelayConnectFailureKind) -> &'static str {
    match kind {
        RelayConnectFailureKind::InvalidInput => {
            "the NWC relay connection input is invalid; check the relays in the pairing string and configure the connection again with --pairing-file"
        }
        RelayConnectFailureKind::Dns => {
            "NWC relay connection failed at DNS resolution; check the relay URL and the network"
        }
        RelayConnectFailureKind::Tcp => {
            "NWC relay connection failed at the TCP connect; the relay is unreachable or refused the connection; check the relay URL, then retry later"
        }
        RelayConnectFailureKind::Tls => {
            "NWC relay connection failed at TLS authentication; check the relay URL and the CA saved with connection configure --ca-file"
        }
        RelayConnectFailureKind::WebSocket => {
            "NWC relay connection failed at the WebSocket handshake or closed the stream; the relay may be refusing or rate-limiting this client; check the relay URL and the CA saved with connection configure --ca-file, then retry later"
        }
        RelayConnectFailureKind::Deadline => {
            "NWC relay connection did not finish within the operation time limit; the relay or wallet service may be slow or rate-limiting; retry later"
        }
        RelayConnectFailureKind::Canceled => {
            "NWC relay connection was cancelled; run connection sync again"
        }
        RelayConnectFailureKind::AuthenticationUnsupported => NIP42,
        RelayConnectFailureKind::Protocol => {
            "the NWC relay broke the Nostr protocol while connecting; retry later or use another relay"
        }
        RelayConnectFailureKind::MissingInfo => {
            "the NWC relay has no usable wallet info event; check that the wallet service is online and uses this relay and that the pairing string is current"
        }
        RelayConnectFailureKind::EventRejected => {
            "the NWC wallet info event was rejected; check that the pairing string is current"
        }
        RelayConnectFailureKind::Authority => {
            "the NWC wallet service does not allow a read-only list_transactions request; create a read-only NWC connection that grants list_transactions"
        }
        RelayConnectFailureKind::CompletedUnusable => {
            "the NWC relay session was unusable after bootstrap; run connection sync again"
        }
    }
}

pub(super) const fn call_reason(kind: RelayCallFailureKind) -> &'static str {
    match kind {
        RelayCallFailureKind::SessionUnavailable => {
            "the NWC relay session expired or was used up; run connection sync again"
        }
        RelayCallFailureKind::InvalidInput => {
            "the NWC request input is invalid; configure the connection again with --pairing-file"
        }
        RelayCallFailureKind::Preparation => {
            "the NWC request could not be prepared; configure the connection again with --pairing-file"
        }
        RelayCallFailureKind::BeforePublication => {
            "the NWC relay connection failed before the request was sent; retry later"
        }
        RelayCallFailureKind::Indeterminate => {
            "NWC request got no reply within the operation time limit, or the relay dropped the connection; the wallet service may be offline or rate-limited by the relay; retry later"
        }
        RelayCallFailureKind::RelayRejected => {
            "the NWC relay rejected the request; it may be rate-limiting or refusing this client; retry later or use another relay"
        }
        RelayCallFailureKind::EventRejected => {
            "the NWC wallet response event was rejected; check that the pairing string is current"
        }
        RelayCallFailureKind::Protocol => {
            "the NWC relay broke the Nostr protocol after the request was sent; retry later or use another relay"
        }
        RelayCallFailureKind::AuthenticationUnsupported => NIP42,
    }
}
