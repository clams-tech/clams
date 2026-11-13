#![doc = r" Per-fetch response-frame capture: wraps the tonic channel and passes every"]
#![doc = r" response frame through unchanged while reconstructing the payload of the"]
#![doc = r" single uncompressed unary protobuf frame. The decoded message is never"]
#![doc = r" re-encoded into the evidence. The declared frame length is checked against"]
#![doc = r" the configured byte bound before any allocation; compressed frames,"]
#![doc = r" truncated frames, and extra messages are rejected, and the payload is"]
#![doc = r" returned only when the generated call succeeds, including its trailers."]

use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

use http_body::Frame;
use tonic::{
    Status,
    body::Body as GrpcWireBody,
    codegen::{Body as HttpBody, Bytes, Service as TowerService, http},
};

use super::types::GrpcError;

#[doc = r" Bounded shared state for one fetch: the declared byte bound and the single"]
#[doc = r" terminal outcome of the response-frame capture, published only once."]
#[derive(Debug)]
pub(super) struct CaptureSlot {
    pub(super) max_response_bytes: usize,
    result: Mutex<Option<CaptureOutcome>>,
}

impl CaptureSlot {
    pub(super) const fn new(max_response_bytes: usize) -> Self {
        Self {
            max_response_bytes,
            result: Mutex::new(None),
        }
    }

    #[doc = r" Record the first terminal outcome. A poisoned lock stays poisoned."]
    fn record(&self, outcome: CaptureOutcome) {
        match self.result.lock() {
            Ok(mut result) => {
                if result.is_none() {
                    *result = Some(outcome);
                }
            }
            Err(poisoned) => drop(poisoned),
        }
    }

    #[doc = r" Take the recorded outcome. A poisoned lock stays poisoned and reports transport failure."]
    pub(super) fn take(&self) -> Option<CaptureOutcome> {
        match self.result.lock() {
            Ok(mut result) => result.take(),
            Err(poisoned) => {
                drop(poisoned);
                Some(CaptureOutcome::Violation(GrpcError::Transport))
            }
        }
    }
}

#[doc = r" The terminal outcome of one response-frame capture."]
#[derive(Debug)]
pub(super) enum CaptureOutcome {
    #[doc = r" The exact frame payload bytes, complete."]
    Exact(Vec<u8>),
    #[doc = r" The frame violated the single-unary-protobuf contract."]
    Violation(GrpcError),
}

#[doc = r" Wraps the per-fetch transport service so the response body's exact"]
#[doc = r" protobuf frame payload is captured into the fetch-scoped slot while every"]
#[doc = r" frame passes through unchanged."]
pub(super) struct CaptureService<S> {
    pub(super) inner: S,
    pub(super) slot: Arc<CaptureSlot>,
}

impl<S> TowerService<http::Request<GrpcWireBody>> for CaptureService<S>
where
    S: TowerService<http::Request<GrpcWireBody>, Response = http::Response<GrpcWireBody>>,
    S::Error: Send + 'static,
    S::Future: Send + 'static,
{
    type Response = http::Response<CapturingBody>;
    type Error = S::Error;
    type Future =
        Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send + 'static>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        TowerService::poll_ready(&mut self.inner, cx)
    }

    fn call(&mut self, request: http::Request<GrpcWireBody>) -> Self::Future {
        let slot = Arc::clone(&self.slot);
        let response = TowerService::call(&mut self.inner, request);
        Box::pin(async move {
            let response = response.await?;
            let (parts, body) = response.into_parts();
            Ok(http::Response::from_parts(
                parts,
                CapturingBody::new(body, slot),
            ))
        })
    }
}

#[doc = r" Response body that passes every frame through unchanged while"]
#[doc = r" reconstructing the exact payload of the single uncompressed unary gRPC"]
#[doc = r" frame, bounded to the fetch's byte limit before any allocation. The"]
#[doc = r" terminal outcome is published when the response's trailers frame arrives,"]
#[doc = r" because the codec consumes the trailers without polling the body to its"]
#[doc = r" end."]
pub(super) struct CapturingBody {
    inner: GrpcWireBody,
    slot: Arc<CaptureSlot>,
    capture: FrameCapture,
}

impl fmt::Debug for CapturingBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CapturingBody")
            .field("phase", &self.capture.phase)
            .field("captured_bytes", &self.capture.payload.len())
            .finish_non_exhaustive()
    }
}

#[doc = r" Frame-reconstruction progress; every buffer is bounded by the byte limit."]
#[derive(Debug)]
enum CapturePhase {
    #[doc = r" Bytes collected so far of the five-byte gRPC frame header."]
    Header(Vec<u8>),
    #[doc = r" Payload bytes still to copy from the declared frame length."]
    Payload(usize),
    #[doc = r" The exact payload was copied; further data is a violation."]
    Done,
}

#[derive(Debug)]
struct FrameCapture {
    max_response_bytes: usize,
    phase: CapturePhase,
    payload: Vec<u8>,
}

#[derive(Debug)]
enum CaptureProgress<'a> {
    #[doc = r" More bytes remain in the same DATA frame after a state transition."]
    Continue(&'a [u8]),
    #[doc = r" The current DATA frame ended before capture could advance further."]
    NeedMore,
    #[doc = r" The complete frame payload has already been collected."]
    Complete,
}

impl FrameCapture {
    const fn new(max_response_bytes: usize) -> Self {
        Self {
            max_response_bytes,
            phase: CapturePhase::Header(Vec::new()),
            payload: Vec::new(),
        }
    }

    #[doc = r" Add one DATA frame's bytes to the bounded unary-frame reconstruction."]
    fn append_data(&mut self, data: &[u8]) -> Result<(), GrpcError> {
        let mut remaining = data;
        loop {
            match self
                .phase
                .consume(remaining, self.max_response_bytes, &mut self.payload)?
            {
                CaptureProgress::Continue(rest) => remaining = rest,
                CaptureProgress::NeedMore | CaptureProgress::Complete => return Ok(()),
            }
        }
    }

    #[doc = r" Take the exact payload only after its declared frame length was met."]
    fn complete(&mut self) -> Result<Vec<u8>, GrpcError> {
        if !matches!(self.phase, CapturePhase::Done) {
            return Err(GrpcError::MalformedResponse);
        }
        Ok(std::mem::take(&mut self.payload))
    }
}

impl CapturePhase {
    fn consume<'a>(
        &mut self,
        data: &'a [u8],
        max_response_bytes: usize,
        payload: &mut Vec<u8>,
    ) -> Result<CaptureProgress<'a>, GrpcError> {
        match self {
            Self::Header(header) => {
                let Some((declared, rest)) =
                    Self::collect_header(header, data, max_response_bytes)?
                else {
                    return Ok(CaptureProgress::NeedMore);
                };
                payload.reserve(declared);
                *self = Self::Payload(declared);
                Ok(CaptureProgress::Continue(rest))
            }
            Self::Payload(remaining_bytes) => {
                let take = data.len().min(*remaining_bytes);
                let Some((payload_part, rest)) = data.split_at_checked(take) else {
                    return Err(GrpcError::MalformedResponse);
                };
                let Some(left) = remaining_bytes.checked_sub(take) else {
                    return Err(GrpcError::MalformedResponse);
                };
                payload.extend_from_slice(payload_part);
                if left > 0 {
                    *remaining_bytes = left;
                    return Ok(CaptureProgress::NeedMore);
                }
                *self = Self::Done;
                Ok(CaptureProgress::Continue(rest))
            }
            Self::Done => {
                if !data.is_empty() {
                    return Err(GrpcError::MalformedResponse);
                }
                Ok(CaptureProgress::Complete)
            }
        }
    }

    fn collect_header<'a>(
        header: &mut Vec<u8>,
        data: &'a [u8],
        max_response_bytes: usize,
    ) -> Result<Option<(usize, &'a [u8])>, GrpcError> {
        let Some(needed) = 5_usize.checked_sub(header.len()) else {
            return Err(GrpcError::MalformedResponse);
        };
        let take = data.len().min(needed);
        let Some((header_part, rest)) = data.split_at_checked(take) else {
            return Err(GrpcError::MalformedResponse);
        };
        header.extend_from_slice(header_part);
        if header.len() < 5 {
            return Ok(None);
        }
        let Ok([compression, length_0, length_1, length_2, length_3]) =
            <[u8; 5]>::try_from(header.as_slice())
        else {
            return Err(GrpcError::MalformedResponse);
        };
        if compression != 0 {
            return Err(GrpcError::MalformedResponse);
        }
        let declared = u32::from_be_bytes([length_0, length_1, length_2, length_3]);
        let Ok(declared) = usize::try_from(declared) else {
            return Err(GrpcError::ResponseTooLarge);
        };
        if declared > max_response_bytes {
            return Err(GrpcError::ResponseTooLarge);
        }
        Ok(Some((declared, rest)))
    }
}

impl CapturingBody {
    fn new(inner: GrpcWireBody, slot: Arc<CaptureSlot>) -> Self {
        Self {
            inner,
            capture: FrameCapture::new(slot.max_response_bytes),
            slot,
        }
    }

    #[doc = r" Fold one DATA frame's bytes into the exact frame reconstruction."]
    fn process_data(&mut self, data: &[u8]) -> Result<(), Status> {
        match self.capture.append_data(data) {
            Ok(()) => Ok(()),
            Err(error) => Err(self.fail(error)),
        }
    }

    #[doc = r" Capture completed DATA or trailer frames while forwarding their bytes unchanged."]
    fn process_frame(&mut self, frame: Frame<Bytes>) -> Result<Frame<Bytes>, Status> {
        match frame.into_data() {
            Ok(data) => {
                self.process_data(&data)?;
                Ok(Frame::data(data))
            }
            Err(frame) => {
                let payload = self.capture.complete().map_err(|error| self.fail(error))?;
                self.slot.record(CaptureOutcome::Exact(payload));
                Ok(frame)
            }
        }
    }

    #[doc = r" Record the violation and build the closed redacted status for it."]
    fn fail(&self, error: GrpcError) -> Status {
        self.slot.record(CaptureOutcome::Violation(error));
        match error {
            GrpcError::ResponseTooLarge => {
                Status::resource_exhausted("LND gRPC response exceeded its byte limit")
            }
            GrpcError::InvalidEndpoint
            | GrpcError::InvalidLimits
            | GrpcError::InvalidMacaroon
            | GrpcError::MacaroonAuthority(_)
            | GrpcError::InvalidLncCredentials
            | GrpcError::PreparedRequestMismatch
            | GrpcError::PreparedGrpcRequestMismatch
            | GrpcError::InvalidPeerExpectation
            | GrpcError::AuthenticatedPeerMismatch
            | GrpcError::MissingAuthenticatedPeer
            | GrpcError::InvalidCertificateAuthority
            | GrpcError::ClientSetup
            | GrpcError::CredentialProfile
            | GrpcError::ChannelSetup
            | GrpcError::Transport
            | GrpcError::Timeout
            | GrpcError::MalformedResponse => {
                Status::internal("LND gRPC response frame was malformed")
            }
        }
    }
}

impl HttpBody for CapturingBody {
    type Data = Bytes;
    type Error = Status;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        match <GrpcWireBody as HttpBody>::poll_frame(Pin::new(&mut this.inner), cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(None) => {
                if !matches!(this.capture.phase, CapturePhase::Done) {
                    return Poll::Ready(Some(Err(this.fail(GrpcError::MalformedResponse))));
                }
                Poll::Ready(None)
            }
            Poll::Ready(Some(Ok(frame))) => match this.process_frame(frame) {
                Ok(frame) => Poll::Ready(Some(Ok(frame))),
                Err(status) => Poll::Ready(Some(Err(status))),
            },
            Poll::Ready(Some(Err(status))) => Poll::Ready(Some(Err(status))),
        }
    }
}

