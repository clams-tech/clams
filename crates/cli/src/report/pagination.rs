#![doc = "Opaque offset pagination cursors shared by bounded report display outputs."]

use serde::{Deserialize, Serialize};

use crate::storage::CliResult;

#[doc = "Default samples returned per display page for time-series reports."]
pub(super) const DEFAULT_SERIES_LIMIT: usize = 200;

#[doc = "Default disposal rows returned per display page for realized-gains reports."]
pub(super) const DEFAULT_ROWS_LIMIT: usize = 50;

#[derive(Debug, Clone, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct ReportPageCursor {
    kind: String,
    generation: u64,
    root_revision: u64,
    offset: usize,
}

#[doc = "Validated page window over an ordered slice of report items."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct PageWindow {
    pub offset: usize,
    pub limit: Option<usize>,
}

impl PageWindow {
    #[doc = "Decodes an optional report cursor and binds it to the current generation and root revision."]
    pub(super) fn decode(
        kind: &str,
        generation: u64,
        root_revision: u64,
        limit: Option<u32>,
        default_limit: Option<usize>,
        cursor: Option<&str>,
    ) -> CliResult<Self> {
        let resolved_limit = match limit {
            Some(value) => Some(usize::try_from(value)?),
            None => default_limit,
        };
        let Some(encoded) = cursor else {
            return Ok(Self {
                offset: 0,
                limit: resolved_limit,
            });
        };
        let decoded: ReportPageCursor = crate::presentation::decode_cursor(encoded, kind)?;
        if decoded.kind != kind
            || decoded.generation != generation
            || decoded.root_revision != root_revision
        {
            return Err(format!(
                "{kind} cursor belongs to another report or journal generation; restart without --cursor"
            )
            .into());
        }
        Ok(Self {
            offset: decoded.offset,
            limit: resolved_limit,
        })
    }

    #[doc = "Returns the sliced sub-window `[offset..end]` for `items` without panicking."]
    pub(super) fn slice<T>(self, items: &[T]) -> &[T] {
        let start = self.offset.min(items.len());
        let end = match self.limit {
            Some(limit) => start.saturating_add(limit).min(items.len()),
            None => items.len(),
        };
        items.get(start..end).unwrap_or(&[])
    }

    #[doc = "Encodes the next-page cursor when `total` has items beyond this window."]
    pub(super) fn next_cursor(
        self,
        kind: &str,
        generation: u64,
        root_revision: u64,
        max_total: usize,
    ) -> CliResult<Option<String>> {
        let Some(limit) = self.limit else {
            return Ok(None);
        };
        let next_offset = self.offset.saturating_add(limit);
        if next_offset >= max_total {
            return Ok(None);
        }
        Self::encode_next(kind, generation, root_revision, next_offset)
    }

    #[doc = "Encodes the next-page cursor when a streamed page reports more rows exist."]
    pub(super) fn next_cursor_if_more(
        self,
        kind: &str,
        generation: u64,
        root_revision: u64,
        has_more: bool,
    ) -> CliResult<Option<String>> {
        if !has_more {
            return Ok(None);
        }
        let Some(limit) = self.limit else {
            return Ok(None);
        };
        let next_offset = self.offset.saturating_add(limit);
        Self::encode_next(kind, generation, root_revision, next_offset)
    }

    fn encode_next(
        kind: &str,
        generation: u64,
        root_revision: u64,
        next_offset: usize,
    ) -> CliResult<Option<String>> {
        let token = ReportPageCursor {
            kind: kind.to_owned(),
            generation,
            root_revision,
            offset: next_offset,
        };
        crate::presentation::encode_cursor(&token).map(Some)
    }
}
