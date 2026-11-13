#![doc = r" Mapping of LND requests to REST paths, methods and queries."]
use clams_http::ApiRoot;
use clams_source::lnd_rest::{Request, TransactionPaginationMode};
use reqwest::{Method, Url};

use super::Error;

pub(super) struct RequestSpec {
    pub(super) method: Method,
    pub(super) url: Url,
    pub(super) body: Option<String>,
}

impl RequestSpec {
    pub(super) fn for_request(endpoint: &ApiRoot, request: &Request) -> Result<Self, Error> {
        let (url, method, body) = match request {
            Request::GetInfo => (endpoint.join("v1/getinfo")?, Method::GET, None),
            Request::ListInvoices(page) => {
                let mut url = endpoint.join("v1/invoices")?;
                url.query_pairs_mut()
                    .append_pair(
                        "pending_only",
                        if page.pending_only() { "true" } else { "false" },
                    )
                    .append_pair("index_offset", &page.index_offset().to_string())
                    .append_pair("num_max_invoices", &page.limit().to_string())
                    .append_pair("reversed", "false");
                (url, Method::GET, None)
            }
            Request::ListPayments(page) => {
                let mut url = endpoint.join("v1/payments")?;
                url.query_pairs_mut()
                    .append_pair("include_incomplete", "true")
                    .append_pair("index_offset", &page.offset().to_string())
                    .append_pair("max_payments", &page.limit().to_string())
                    .append_pair("reversed", "false")
                    .append_pair("count_total_payments", "false")
                    .append_pair("creation_date_start", "0")
                    .append_pair("creation_date_end", "0");
                (url, Method::GET, None)
            }
            Request::ForwardingHistory(page) => (
                endpoint.join("v1/switch")?,
                Method::POST,
                Some(format!(
                    "{{\"start_time\":\"{}\",\"end_time\":\"{}\",\"index_offset\":{},\"num_max_events\":{},\"peer_alias_lookup\":false}}",
                    page.start_time(),
                    page.end_time(),
                    page.index_offset(),
                    page.limit(),
                )),
            ),
            Request::GetTransactions(page) => {
                let mut url = endpoint.join("v1/transactions")?;
                {
                    let mut query = url.query_pairs_mut();
                    query
                        .append_pair("start_height", &page.start_height().to_string())
                        .append_pair("end_height", &page.end_height().to_string())
                        .append_pair("account", page.account());
                    if page.mode() == TransactionPaginationMode::Indexed {
                        query
                            .append_pair("index_offset", &page.index_offset().to_string())
                            .append_pair("max_transactions", &page.max_transactions().to_string());
                    }
                }
                (url, Method::GET, None)
            }
            Request::ListChannels(_) => {
                let mut url = endpoint.join("v1/channels")?;
                url.query_pairs_mut()
                    .append_pair("active_only", "false")
                    .append_pair("inactive_only", "false")
                    .append_pair("public_only", "false")
                    .append_pair("private_only", "false")
                    .append_pair("peer", "")
                    .append_pair("peer_alias_lookup", "false");
                (url, Method::GET, None)
            }
            Request::ClosedChannels(_) => {
                let mut url = endpoint.join("v1/channels/closed")?;
                url.query_pairs_mut()
                    .append_pair("cooperative", "false")
                    .append_pair("local_force", "false")
                    .append_pair("remote_force", "false")
                    .append_pair("breach", "false")
                    .append_pair("funding_canceled", "false")
                    .append_pair("abandoned", "false");
                (url, Method::GET, None)
            }
        };
        Ok(Self { method, url, body })
    }
}
