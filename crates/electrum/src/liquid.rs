#![doc = r" Liquid Electrum response type."]
use clams_source::liquid_electrum::Request;
use std::fmt;

#[doc = r" Exact bounded frame evidence returned for one native Liquid request."]
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq)]
pub struct LiquidResponse {
    #[doc = r" Native request whose method and parameters were sent."]
    pub request: Request,
    #[doc = r" Numeric id placed on the wire for this request."]
    #[doc = ""]
    #[doc = r" The raw body may contain a malformed frame or a different response id;"]
    #[doc = r" this field records the sent id and does not certify the body."]
    pub request_id: u64,
    #[doc = r" Exact bounded response bytes without the terminating newline."]
    pub body: Vec<u8>,
}

impl LiquidResponse {
    #[doc = r" Construct a Liquid Electrum response from its request, wire id, and raw body."]
    #[must_use]
    pub const fn new(request: Request, request_id: u64, body: Vec<u8>) -> Self {
        Self {
            request,
            request_id,
            body,
        }
    }
}

impl fmt::Debug for LiquidResponse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LiquidResponse")
            .field("request", &self.request)
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}
