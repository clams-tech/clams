#![doc = " One bounded protobuf request path shared by direct gRPC and LNC."]

use std::error::Error as StdError;

use lnd_rs::proto::lnrpc::lightning_client::LightningClient;
use tonic::{
    Request as GrpcCall,
    body::Body as GrpcWireBody,
    codegen::{Service as TowerService, http},
    transport::Uri,
};

use super::{
    capture::{CaptureOutcome, CaptureService, CaptureSlot},
    request::{ProtoRequest, map_status, proto_request},
    types::{GrpcError, GrpcLimits, GrpcMacaroon, GrpcResponse},
};

#[doc = " Calls one closed request and returns its exact bounded response frame."]
pub(super) async fn perform<S>(
    service: S,
    request: &clams_source::lnd_rest::Request,
    macaroon: &GrpcMacaroon,
    limits: GrpcLimits,
    origin: Option<Uri>,
) -> Result<GrpcResponse, GrpcError>
where
    S: TowerService<http::Request<GrpcWireBody>, Response = http::Response<GrpcWireBody>>
        + Clone
        + Send
        + Sync
        + 'static,
    S::Error: Into<Box<dyn StdError + Send + Sync>> + Send + Sync + 'static,
    S::Future: Send + 'static,
{
    let slot = std::sync::Arc::new(CaptureSlot::new(limits.max_response_bytes()));
    let capture = CaptureService {
        inner: service,
        slot: std::sync::Arc::clone(&slot),
    };
    let mut client = if let Some(origin) = origin {
        LightningClient::with_origin(capture, origin)
    } else {
        LightningClient::new(capture)
    }
    .max_decoding_message_size(limits.max_response_bytes());
    let call = dispatch_request(&mut client, proto_request(request), macaroon, limits).await;
    let body = captured_body(call, &slot)?;
    Ok(GrpcResponse {
        request: *request,
        body,
    })
}

async fn dispatch_request<S>(
    client: &mut LightningClient<CaptureService<S>>,
    request: ProtoRequest,
    macaroon: &GrpcMacaroon,
    limits: GrpcLimits,
) -> Result<(), tonic::Status>
where
    S: TowerService<http::Request<GrpcWireBody>, Response = http::Response<GrpcWireBody>>
        + Clone
        + Send
        + Sync
        + 'static,
    S::Error: Into<Box<dyn StdError + Send + Sync>> + Send + Sync + 'static,
    S::Future: Send + 'static,
{
    match request {
        ProtoRequest::GetInfo(message) => client
            .get_info(prepared(message, macaroon, limits))
            .await
            .map(drop),
        ProtoRequest::ListInvoices(message) => client
            .list_invoices(prepared(message, macaroon, limits))
            .await
            .map(drop),
        ProtoRequest::ListPayments(message) => client
            .list_payments(prepared(message, macaroon, limits))
            .await
            .map(drop),
        ProtoRequest::ForwardingHistory(message) => client
            .forwarding_history(prepared(message, macaroon, limits))
            .await
            .map(drop),
        ProtoRequest::GetTransactions(message) => client
            .get_transactions(prepared(message, macaroon, limits))
            .await
            .map(drop),
        ProtoRequest::ListChannels(message) => client
            .list_channels(prepared(message, macaroon, limits))
            .await
            .map(drop),
        ProtoRequest::ClosedChannels(message) => client
            .closed_channels(prepared(message, macaroon, limits))
            .await
            .map(drop),
    }
}

fn captured_body(
    call: Result<(), tonic::Status>,
    slot: &CaptureSlot,
) -> Result<Vec<u8>, GrpcError> {
    if let Err(status) = call {
        return Err(match slot.take() {
            Some(CaptureOutcome::Violation(error)) => error,
            _ => map_status(&status),
        });
    }
    let Some(CaptureOutcome::Exact(body)) = slot.take() else {
        return Err(GrpcError::MalformedResponse);
    };
    Ok(body)
}

fn prepared<T>(message: T, macaroon: &GrpcMacaroon, limits: GrpcLimits) -> GrpcCall<T> {
    let mut call = GrpcCall::new(message);
    let (key, value) = macaroon.metadata();
    call.metadata_mut().insert(key, value);
    call.set_timeout(limits.deadline());
    call
}
