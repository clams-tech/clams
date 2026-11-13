#![doc = " Bounded async direct-gRPC fetch against LND's `lnrpc.Lightning`"]
#![doc = " read surface."]
#![doc = ""]
#![doc = " Like the REST client it closes over one explicit origin, one validated"]
#![doc = " read-only macaroon, and finite bounds. Every call attaches the macaroon as"]
#![doc = " gRPC metadata, enforces a total deadline, and bounds the response."]
#![doc = " A request is prepared synchronously before entering an async runtime. It"]
#![doc = " resolves at most sixteen addresses through the process-owned bounded DNS"]
#![doc = " service, then binds the closed request and same-client capability to one"]
#![doc = " monotonic deadline. The first fetch opens a channel using those numeric"]
#![doc = " addresses while the original HTTPS URI remains the TLS Host/SNI authority;"]
#![doc = " the client keeps it, later fetches multiplex over that one HTTP/2"]
#![doc = " connection, and any failed fetch drops it so the next one reconnects."]
#![doc = " Failures are closed, redacted variants; a call is never retried."]
#![doc = ""]
#![doc = " # TLS"]
#![doc = ""]
#![doc = " `Trust::WebPki` uses tonic's bundled Web PKI roots explicitly."]
#![doc = " `Trust::AdditionalPem` builds one strict verifier"]
#![doc = " at construction from the bundled Web PKI roots extended with the"]
#![doc = " operator's PEM bundle, and every channel uses it through tonic's"]
#![doc = " `tls_config_with_verifier`. Chain, expiry, hostname/SAN, extended-key-"]
#![doc = " usage, and handshake-signature verification remain `webpki`/rustls'. The"]
#![doc = " only exception is the narrow operator-declared LND leaf pin in"]
#![doc = " `crate::tls`: a presented end entity is accepted through the fallback"]
#![doc = " only when the stock validation rejects it specifically with the `CA:TRUE`"]
#![doc = " flag error, the presented bytes are byte-identical to a `serverAuth`"]
#![doc = " certificate in the operator bundle, and its subject alternative names"]
#![doc = " still match the endpoint host."]
#![doc = ""]
#![doc = " # Evidence"]
#![doc = ""]
#![doc = " A successful call returns the exact protobuf wire bytes of the response"]
#![doc = " frame payload, including fields unknown to the local `lnrpc` schema. The"]
#![doc = " per-fetch capture service wraps the tonic channel and passes every"]
#![doc = " response frame through unchanged while reconstructing the payload of the"]
#![doc = " single uncompressed unary protobuf frame; the decoded message is never"]
#![doc = " re-encoded into the evidence. The declared frame length is checked against"]
#![doc = " the configured byte bound before any allocation; compressed frames,"]
#![doc = " truncated frames, and extra messages are rejected, and the payload is"]
#![doc = " returned only when the generated call succeeds, including its trailers."]
#![doc = " `max_decoding_message_size` still bounds the decoded message."]

mod capture;
mod client;
mod connector;
mod failure;
mod lnc;
mod request;
mod rpc;
mod types;

pub use client::{GrpcAccess, GrpcClient, PreparedGrpcRequest};
pub use lnc::{LncAccess, LncGrpcClient, PreparedLncRequest};
pub use request::{ProtoRequest, proto_request};
pub use types::{
    GrpcEndpoint, GrpcError, GrpcLimits, GrpcMacaroon, GrpcResponse, LncGrpcResponse,
    LncPairingCredentials, LncPeerExpectation,
};
