#![doc = r" Report evidence text."]

use serde_json::error::Category;

#[doc = r" Render retained evidence bytes as JSON: the parsed document when the bytes are JSON,"]
#[doc = r" otherwise the byte array, so opaque evidence stays visible."]
pub(super) fn evidence_text(bytes: &[u8]) -> Result<String, serde_json::Error> {
    match serde_json::from_slice::<serde_json::Value>(bytes) {
        Ok(value) => serde_json::to_string(&value),
        Err(error) => match error.classify() {
            Category::Syntax | Category::Data | Category::Eof => serde_json::to_string(bytes),
            Category::Io => Err(error),
        },
    }
}
