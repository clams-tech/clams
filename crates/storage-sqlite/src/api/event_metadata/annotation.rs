#![doc = r" Validated journal tags and notes."]

use thiserror::Error;

use super::{MAX_EVENT_NOTE_BYTES, MAX_EVENT_TAG_BYTES};

#[doc = r" Separator the journal-entries CSV places between tags in one cell; tags never contain it."]
pub const EVENT_TAG_SEPARATOR: char = ',';

#[doc = r" Reason a user-supplied tag or note was rejected."]
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum EventAnnotationTextError {
    #[doc = r" The text is empty once surrounding whitespace is removed."]
    #[error("{kind} is empty")]
    Empty {
        #[doc = r" Which annotation text was rejected."]
        kind: &'static str,
    },
    #[doc = r" The normalized text exceeds its UTF-8 byte bound."]
    #[error("{kind} is {actual} bytes; the maximum is {maximum}")]
    TooLong {
        #[doc = r" Which annotation text was rejected."]
        kind: &'static str,
        #[doc = r" Maximum normalized UTF-8 bytes."]
        maximum: usize,
        #[doc = r" Normalized UTF-8 bytes supplied."]
        actual: usize,
    },
    #[doc = r" The text contains a Unicode control character, including line breaks."]
    #[error("{kind} contains a control character")]
    ControlCharacter {
        #[doc = r" Which annotation text was rejected."]
        kind: &'static str,
    },
    #[doc = r" Stored text differs from its normalized form."]
    #[error("stored {kind} is not in normalized form")]
    NotNormalized {
        #[doc = r" Which annotation text was rejected."]
        kind: &'static str,
    },
    #[doc = r" A tag contains the reserved tag-list separator."]
    #[error("a tag must not contain `{EVENT_TAG_SEPARATOR}`")]
    ReservedSeparator,
}

fn trimmed_text(kind: &'static str, raw: &str) -> Result<String, EventAnnotationTextError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(EventAnnotationTextError::Empty { kind });
    }
    if trimmed.chars().any(char::is_control) {
        return Err(EventAnnotationTextError::ControlCharacter { kind });
    }
    Ok(trimmed.to_owned())
}

fn bounded_text(
    kind: &'static str,
    value: String,
    maximum: usize,
) -> Result<String, EventAnnotationTextError> {
    if value.len() > maximum {
        return Err(EventAnnotationTextError::TooLong {
            kind,
            maximum,
            actual: value.len(),
        });
    }
    Ok(value)
}

#[doc = r" A normalized user tag for a journal."]
#[doc = r""]
#[doc = r" Parsing trims surrounding whitespace and applies Unicode lowercase, so `Tax` and"]
#[doc = r" ` tax ` name the same tag. A tag is nonempty, has no control characters or"]
#[doc = r" [`EVENT_TAG_SEPARATOR`], and is at most [`MAX_EVENT_TAG_BYTES`] bytes after"]
#[doc = r" normalization. A tag is a user label, not accounting evidence."]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EventTag(String);

impl EventTag {
    #[doc = r" Normalizes and validates one tag."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first violated rule: empty, control character, reserved separator, or length."]
    pub fn parse(raw: &str) -> Result<Self, EventAnnotationTextError> {
        let trimmed = trimmed_text("tag", raw)?;
        if trimmed.contains(EVENT_TAG_SEPARATOR) {
            return Err(EventAnnotationTextError::ReservedSeparator);
        }
        bounded_text("tag", trimmed.to_lowercase(), MAX_EVENT_TAG_BYTES).map(Self)
    }

    #[doc = r" Checks that stored text is already in normalized form."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the parse error, or `NotNormalized` when parsing would change the text."]
    pub fn require_canonical(stored: &str) -> Result<(), EventAnnotationTextError> {
        if Self::parse(stored)?.as_str() == stored {
            Ok(())
        } else {
            Err(EventAnnotationTextError::NotNormalized { kind: "tag" })
        }
    }

    #[doc = r" Returns the normalized tag text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for EventTag {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[doc = r" A bounded single-line user note for a journal."]
#[doc = r""]
#[doc = r" Parsing trims surrounding whitespace and preserves case. A note is nonempty, has"]
#[doc = r" no control characters, and is at most [`MAX_EVENT_NOTE_BYTES`] bytes. Clearing"]
#[doc = r" a note is a separate operation, not an empty note. A note is a user remark, not"]
#[doc = r" accounting evidence."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EventNote(String);

impl EventNote {
    #[doc = r" Trims and validates one note."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the first violated rule: empty, control character, or length."]
    pub fn parse(raw: &str) -> Result<Self, EventAnnotationTextError> {
        let trimmed = trimmed_text("note", raw)?;
        bounded_text("note", trimmed, MAX_EVENT_NOTE_BYTES).map(Self)
    }

    #[doc = r" Checks that stored text is already in trimmed form."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the parse error, or `NotNormalized` when parsing would change the text."]
    pub fn require_canonical(stored: &str) -> Result<(), EventAnnotationTextError> {
        if Self::parse(stored)?.as_str() == stored {
            Ok(())
        } else {
            Err(EventAnnotationTextError::NotNormalized { kind: "note" })
        }
    }

    #[doc = r" Returns the trimmed note text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

