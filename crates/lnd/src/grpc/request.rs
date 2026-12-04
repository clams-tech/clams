#![doc = r" Mapping of the closed read-only `Request` set to closed `lnrpc` messages"]
#![doc = r" and of gRPC status codes to redacted `GrpcError` verdicts."]

use lnd_rs::proto::lnrpc::{
    ClosedChannelsRequest, ForwardingHistoryRequest, GetInfoRequest, GetTransactionsRequest,
    ListChannelsRequest, ListInvoiceRequest, ListPaymentsRequest,
};
use tonic::{Code, Status};

use super::types::GrpcError;
use clams_source::lnd_rest::Request;
use clams_source::lnd_rest::TransactionPaginationMode;

#[doc = r" The closed `lnrpc` request message for one closed read-only request."]
#[non_exhaustive]
#[derive(Debug)]
pub enum ProtoRequest {
    #[doc = r" `lnrpc.Lightning/GetInfo`."]
    GetInfo(GetInfoRequest),
    #[doc = r" `lnrpc.Lightning/ListInvoices`."]
    ListInvoices(ListInvoiceRequest),
    #[doc = r" `lnrpc.Lightning/ListPayments`."]
    ListPayments(ListPaymentsRequest),
    #[doc = r" `lnrpc.Lightning/ForwardingHistory`."]
    ForwardingHistory(ForwardingHistoryRequest),
    #[doc = r" `lnrpc.Lightning/GetTransactions`."]
    GetTransactions(GetTransactionsRequest),
    #[doc = r" `lnrpc.Lightning/ListChannels`."]
    ListChannels(ListChannelsRequest),
    #[doc = r" `lnrpc.Lightning/ClosedChannels`."]
    ClosedChannels(ClosedChannelsRequest),
}

#[doc = r" Build the closed `lnrpc` request message for the closed read-only request"]
#[doc = r" set."]
#[must_use]
pub fn proto_request(request: &Request) -> ProtoRequest {
    match request {
        Request::GetInfo => ProtoRequest::GetInfo(GetInfoRequest {}),
        Request::ListInvoices(page) => ProtoRequest::ListInvoices(ListInvoiceRequest {
            pending_only: page.pending_only(),
            index_offset: page.index_offset(),
            num_max_invoices: u64::from(page.limit()),
            reversed: false,
            creation_date_start: 0,
            creation_date_end: 0,
        }),
        Request::ListPayments(page) => ProtoRequest::ListPayments(ListPaymentsRequest {
            include_incomplete: true,
            index_offset: page.index_offset(),
            max_payments: u64::from(page.limit()),
            reversed: false,
            count_total_payments: false,
            creation_date_start: 0,
            creation_date_end: 0,
            omit_hops: false,
        }),
        Request::ForwardingHistory(page) => {
            ProtoRequest::ForwardingHistory(ForwardingHistoryRequest {
                start_time: page.start_time(),
                end_time: page.end_time(),
                index_offset: page.index_offset(),
                num_max_events: u32::from(page.limit()),
                peer_alias_lookup: false,
                incoming_chan_ids: Vec::new(),
                outgoing_chan_ids: Vec::new(),
            })
        }
        Request::GetTransactions(page) => {
            let (index_offset, max_transactions) =
                if page.mode() == TransactionPaginationMode::Indexed {
                    (page.index_offset(), u32::from(page.max_transactions()))
                } else {
                    (0, 0)
                };
            ProtoRequest::GetTransactions(GetTransactionsRequest {
                start_height: page.start_height().cast_signed(),
                end_height: page.end_height(),
                account: page.account().to_owned(),
                index_offset,
                max_transactions,
            })
        }
        Request::ListChannels(_) => ProtoRequest::ListChannels(ListChannelsRequest {
            active_only: false,
            inactive_only: false,
            public_only: false,
            private_only: false,
            peer: Vec::new(),
            peer_alias_lookup: false,
        }),
        Request::ClosedChannels(_) => ProtoRequest::ClosedChannels(ClosedChannelsRequest {
            cooperative: false,
            local_force: false,
            remote_force: false,
            breach: false,
            funding_canceled: false,
            abandoned: false,
        }),
    }
}

#[doc = r" Map a terminal gRPC status to the redacted `GrpcError` verdict."]
pub(super) fn map_status(status: &Status) -> GrpcError {
    match status.code() {
        Code::DeadlineExceeded => GrpcError::Timeout,
        Code::ResourceExhausted | Code::OutOfRange => GrpcError::ResponseTooLarge,
        Code::Ok
        | Code::Cancelled
        | Code::Unknown
        | Code::InvalidArgument
        | Code::NotFound
        | Code::AlreadyExists
        | Code::PermissionDenied
        | Code::FailedPrecondition
        | Code::Aborted
        | Code::Unauthenticated
        | Code::Internal
        | Code::Unavailable
        | Code::DataLoss
        | Code::Unimplemented => GrpcError::Transport,
    }
}
