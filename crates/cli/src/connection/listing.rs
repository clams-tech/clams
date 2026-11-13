#![doc = r" Listing of connections with their sync status."]

use std::num::NonZeroU32;

use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_storage_sqlite::api::PageLimit;
use serde_json::json;

use crate::{
    args::connection::ListArgs,
    storage::{CliResult, Output, output},
    table,
};

pub(super) fn list(args: ListArgs) -> CliResult<Output> {
    let rows = NonZeroU32::new(args.limit).ok_or("page limit must be greater than zero")?;
    let cursor = args
        .cursor
        .map(|value| serde_json::from_str(&value))
        .transpose()?;
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let page = read.connection_descriptors_by_label(cursor.as_ref(), PageLimit::new(rows)?)?;
    let mut rows = Vec::with_capacity(page.items.len());
    let mut items = Vec::with_capacity(page.items.len());
    for descriptor in &page.items {
        let (item, last_sync) = super::display::display_descriptor(&read, descriptor)?;
        rows.push(super::display::human_row(descriptor, last_sync));
        items.push(item);
    }
    let message = if page.items.is_empty() {
        "No connections".to_owned()
    } else {
        let mut message = table::render(&["ID", "KIND", "STATE", "LABEL", "LAST SYNC"], &rows);
        if let Some(next) = &page.next {
            crate::presentation::push_continuation(&mut message, &serde_json::to_string(next)?);
        }
        message
    };
    output(
        message,
        json!({ "schema": "clams.connection-list.v1", "items": items, "next": page.next }),
    )
}
