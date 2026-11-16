#![doc = r" Example Bank's HTTP API, called through the host's `clams:connector/http` import."]

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::bindings::clams::connector::http::{self, Request};

#[doc = r" Example Bank's origin; the manifest must approve it or the host refuses every request."]
const ORIGIN: &str = "https://bank.example";

#[doc = r" A started authorization."]
#[derive(Deserialize)]
pub(crate) struct Started {
    #[doc = r" The page the user approves access on, on the approved origin."]
    pub(crate) url: String,
    #[doc = r" The token that polls this authorization."]
    pub(crate) poll_token: String,
}

#[doc = r" Where an authorization stands."]
#[derive(Deserialize)]
pub(crate) struct Polled {
    #[doc = r" `pending`, `authorized` or `denied`."]
    pub(crate) status: String,
    #[doc = r" The access token, once authorized."]
    pub(crate) token: Option<String>,
    #[doc = r" Why access was denied."]
    pub(crate) reason: Option<String>,
}

#[doc = r" One of the user's Example Bank accounts."]
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Account {
    #[doc = r" The bank's stable account id."]
    pub(crate) id: String,
    #[doc = r" `checking`, `savings` or `card`."]
    pub(crate) kind: String,
    #[doc = r" The account's display name."]
    pub(crate) name: Option<String>,
}

#[doc = r" One transaction."]
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Transaction {
    #[doc = r" The bank's stable transaction id."]
    pub(crate) id: String,
    #[doc = r" The account it belongs to."]
    pub(crate) account_id: String,
    #[doc = r" `posted`, `pending` or `cancelled`."]
    pub(crate) status: String,
    #[doc = r" When it posted, in Unix seconds."]
    pub(crate) posted_at: i64,
    #[doc = r" US cents; positive adds money to the account, negative takes it out."]
    pub(crate) amount_cents: i64,
    #[doc = r" The bank's description."]
    pub(crate) description: Option<String>,
}

#[doc = r" One page of transactions."]
#[derive(Deserialize)]
pub(crate) struct Page {
    #[doc = r" Every account of the user."]
    pub(crate) accounts: Vec<Account>,
    #[doc = r" Transactions after the request's cursor, oldest first."]
    pub(crate) transactions: Vec<Transaction>,
    #[doc = r" The cursor that resumes after this page."]
    pub(crate) next_cursor: String,
    #[doc = r" Whether another page follows now."]
    pub(crate) has_more: bool,
}

#[doc = r" Sends a request, with `token` as its bearer token unless it is empty, and returns the status"]
#[doc = r" and body."]
fn send(method: &str, path: &str, token: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let token =
        std::str::from_utf8(token).map_err(|error| format!("the token is not text: {error}"))?;
    let mut headers = vec![("accept".to_owned(), "application/json".to_owned())];
    if !token.is_empty() {
        headers.push(("authorization".to_owned(), format!("Bearer {token}")));
    }
    let response = http::fetch(&Request {
        method: method.to_owned(),
        url: format!("{ORIGIN}{path}"),
        headers,
        body: Vec::new(),
    })?;
    Ok((response.status, response.body))
}

#[doc = r" Sends a request and decodes a 200 response; any other status fails with a message that names"]
#[doc = r" the path but never the token."]
fn call<T: DeserializeOwned>(method: &str, path: &str, token: &[u8]) -> Result<T, String> {
    let (status, body) = send(method, path, token)?;
    if status != 200 {
        return Err(format!("Example Bank answered HTTP {status} to {path}"));
    }
    serde_json::from_slice(&body).map_err(|error| {
        format!("Example Bank's answer to {path} is not the documented JSON: {error}")
    })
}

pub(crate) fn begin_authorization() -> Result<Started, String> {
    call("POST", "/v1/authorizations", &[])
}

pub(crate) fn poll_authorization(poll_token: &[u8]) -> Result<Polled, String> {
    call("POST", "/v1/authorizations/poll", poll_token)
}

pub(crate) fn revoke(token: &[u8]) -> Result<(), String> {
    let (status, _) = send("POST", "/v1/revoke", token)?;
    match status {
        200 | 204 | 404 => Ok(()),
        status => Err(format!(
            "Example Bank answered HTTP {status} to revoking access"
        )),
    }
}

#[doc = r" The page after `cursor`, or from the start without one; `None` when the bank answers 410"]
#[doc = r" because the cursor expired."]
pub(crate) fn transactions(token: &[u8], cursor: Option<&[u8]>) -> Result<Option<Page>, String> {
    let path = match cursor {
        None => "/v1/transactions".to_owned(),
        Some(cursor) => {
            let cursor = std::str::from_utf8(cursor)
                .map_err(|error| format!("the stored cursor is not text: {error}"))?;
            format!("/v1/transactions?cursor={cursor}")
        }
    };
    let (status, body) = send("GET", &path, token)?;
    if status == 410 {
        return Ok(None);
    }
    if status != 200 {
        return Err(format!(
            "Example Bank answered HTTP {status} to /v1/transactions"
        ));
    }
    serde_json::from_slice(&body).map(Some).map_err(|error| {
        format!("Example Bank's transactions are not the documented JSON: {error}")
    })
}
