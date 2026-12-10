#![doc = r" Links the `clams:connector/http` import onto a connector plugin store, enforcing stop checks and recording outbound secrets."]

use std::time::Instant;

use wasmtime::component::Linker;
use wasmtime::{Engine, StoreContextMut};

use crate::fetch::{MAX_BATCH_REQUESTS, Refused, prepare_request, send, send_batch};
use crate::sandbox::CallState;
use crate::wit;

fn check_stop(store: &mut StoreContextMut<'_, CallState>) -> wasmtime::Result<()> {
    if store.data().is_cancelled() {
        store.data_mut().mark_cancelled();
        return Err(wasmtime::Error::msg("the plugin call was cancelled"));
    }
    if Instant::now() >= store.data().deadline() {
        store.data_mut().mark_wall_time();
        return Err(wasmtime::Error::msg("the plugin exceeded its wall time"));
    }
    Ok(())
}

fn refuse_origin(store: &mut StoreContextMut<'_, CallState>, origin: String) -> wasmtime::Error {
    store.data_mut().refuse_origin(origin);
    wasmtime::Error::msg("the plugin fetched an unapproved origin")
}

fn handle_fetch(
    mut store: StoreContextMut<'_, CallState>,
    request: wit::Request,
) -> wasmtime::Result<(Result<wit::Response, String>,)> {
    check_stop(&mut store)?;
    let fetchers = store.data().fetchers().clone();
    let deadline = store.data().deadline();
    let cancellation = store.data().cancellation().clone();
    let mut outbound_secrets = Vec::new();
    let prepared = prepare_request(&fetchers, request, &mut outbound_secrets);
    store.data_mut().record_outbound_secrets(outbound_secrets)?;
    check_stop(&mut store)?;
    let prepared = match prepared {
        Ok(Ok(prepared)) => prepared,
        Ok(Err(message)) => return Ok((Err(message),)),
        Err(Refused(origin)) => return Err(refuse_origin(&mut store, origin)),
    };
    let response = send(prepared, deadline, &cancellation);
    check_stop(&mut store)?;
    Ok((response,))
}

fn handle_fetch_batch(
    mut store: StoreContextMut<'_, CallState>,
    requests: Vec<wit::Request>,
) -> wasmtime::Result<(Vec<Result<wit::Response, String>>,)> {
    check_stop(&mut store)?;
    if requests.len() > MAX_BATCH_REQUESTS {
        return Err(wasmtime::Error::msg(format!(
            "fetch-batch accepts at most {MAX_BATCH_REQUESTS} requests"
        )));
    }
    let fetchers = store.data().fetchers().clone();
    let deadline = store.data().deadline();
    let cancellation = store.data().cancellation().clone();
    let mut prepared = Vec::with_capacity(requests.len());
    for request in requests {
        let mut outbound_secrets = Vec::new();
        let entry = prepare_request(&fetchers, request, &mut outbound_secrets);
        store.data_mut().record_outbound_secrets(outbound_secrets)?;
        match entry {
            Ok(entry) => prepared.push(entry),
            Err(Refused(origin)) => return Err(refuse_origin(&mut store, origin)),
        }
    }
    check_stop(&mut store)?;
    let responses = send_batch(prepared, deadline, &cancellation);
    check_stop(&mut store)?;
    Ok((responses,))
}

pub(super) fn link_http(engine: &Engine, http: &str) -> wasmtime::Result<Linker<CallState>> {
    let mut linker = Linker::new(engine);
    let mut instance = linker.instance(http)?;
    instance.func_wrap(
        "fetch",
        |store: StoreContextMut<'_, CallState>, (request,): (wit::Request,)| {
            handle_fetch(store, request)
        },
    )?;
    instance.func_wrap(
        "fetch-batch",
        |store: StoreContextMut<'_, CallState>, (requests,): (Vec<wit::Request>,)| {
            handle_fetch_batch(store, requests)
        },
    )?;
    Ok(linker)
}
