#![doc = "Loads the retained statement policy for a source and binding."]

use super::Policy;
use crate::{projection::ProjectionError, river::RIVER_SOURCE};

pub(super) fn load(source: &str, binding: &str) -> Result<Policy, ProjectionError> {
    optional(source, binding)?.ok_or(ProjectionError::InvalidRequest(
        "statement archive names an unsupported source; re-import the statement",
    ))
}

pub(super) fn optional(source: &str, binding: &str) -> Result<Option<Policy>, ProjectionError> {
    Ok(Some(match source {
        RIVER_SOURCE => Policy::River(serde_json::from_str(binding)?),
        crate::PHOENIX_PAYMENT_HISTORY_SOURCE | crate::PHOENIXD_PAYMENT_HISTORY_SOURCE => {
            Policy::Phoenix(serde_json::from_str(binding)?)
        }
        crate::custom::CUSTOM_SOURCE => Policy::Custom(Box::new(serde_json::from_str(binding)?)),
        _ => return Ok(None),
    }))
}
