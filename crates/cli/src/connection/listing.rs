#![doc = r" Listing of connections with their sync status."]

use std::num::NonZeroU32;

use clams_storage_sqlite::api::{ConnectionState, PageLimit};
use serde_json::json;

use crate::{
    args::connection::ListArgs,
    storage::{CliResult, Output, output},
    table,
};

pub(super) fn list(args: &ListArgs) -> CliResult<Output> {
    let rows = NonZeroU32::new(args.limit).ok_or("page limit must be greater than zero")?;
    let cursor = crate::presentation::decode_optional_cursor(args.cursor.as_deref(), "connection")?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let (state, empty) = if args.deleted {
        (ConnectionState::Deleted, "No deleted connections")
    } else {
        (
            ConnectionState::Active,
            "No connections; add one with clams connection add KIND",
        )
    };
    let page =
        read.connection_descriptors_by_label(state, cursor.as_ref(), PageLimit::new(rows)?)?;
    let mut rows = Vec::with_capacity(page.items.len());
    let mut items = Vec::with_capacity(page.items.len());
    for descriptor in &page.items {
        let (item, last_sync) = super::display::display_descriptor(&read, descriptor)?;
        rows.push(super::display::human_row(descriptor, last_sync));
        items.push(item);
    }
    let next = crate::presentation::encode_optional_cursor(page.next.as_ref())?;
    let message = if page.items.is_empty() {
        empty.to_owned()
    } else {
        let mut message = table::render(&super::display::HEADINGS, &rows);
        if let Some(cursor) = next.as_deref() {
            crate::presentation::push_continuation(&mut message, cursor);
        }
        message
    };
    output(
        message,
        json!({ "schema": "clams.connection-list.v1", "items": items, "next": next }),
    )
}
