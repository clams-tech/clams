#![doc = "The one JSON shape that reports what a write command applied or what its `--dry-run` would apply."]

use serde_json::{Value, json};

#[doc = "What one write command did, or would do under `--dry-run`."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WriteStatus {
    #[doc = "The change was committed."]
    Applied,
    #[doc = "The request matched the stored state, so nothing was committed."]
    Unchanged,
    #[doc = "A `--dry-run` validated the change and wrote nothing."]
    DryRun {
        #[doc = "Whether applying the same request now would change stored state."]
        would_change: bool,
    },
}

impl WriteStatus {
    #[doc = "The status of a committed write that reports whether it changed anything."]
    #[must_use]
    pub(crate) const fn committed(changed: bool) -> Self {
        if changed {
            Self::Applied
        } else {
            Self::Unchanged
        }
    }

    #[doc = "The JSON `status` value: `applied`, `unchanged` or `dry_run`."]
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Unchanged => "unchanged",
            Self::DryRun { .. } => "dry_run",
        }
    }

    #[doc = "Adds `status` to a result object, and `dry_run: true` with `would_change` for a dry run."]
    #[doc = ""]
    #[doc = "Callers pass a JSON object literal; any other value is returned as given."]
    #[must_use]
    pub(crate) fn with(self, mut value: Value) -> Value {
        if let Some(object) = value.as_object_mut() {
            object.insert("status".to_owned(), json!(self.as_str()));
            if let Self::DryRun { would_change } = self {
                object.insert("dry_run".to_owned(), json!(true));
                object.insert("would_change".to_owned(), json!(would_change));
            }
        }
        value
    }
}
