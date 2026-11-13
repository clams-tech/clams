#![doc = r" Journal tags and notes attached to report journals."]

#[doc = r" Separator between tags in the CSV `tags` cell."]
#[doc = r""]
#[doc = r" Journal tags validated by the storage owner never contain this character, so the"]
#[doc = r" cell splits back into the exact tag list."]
pub const TAG_LIST_SEPARATOR: char = ',';

#[doc = r" User tags and note attached to one journal, carried into report rows unchanged."]
#[doc = r""]
#[doc = r" The report neither validates nor interprets this text: the metadata owner supplies"]
#[doc = r" already-normalized values. Annotations are user remarks, not accounting evidence,"]
#[doc = r" and never change amounts, accounts, or coverage."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JournalAnnotation {
    event_id: Option<String>,
    tags: Vec<String>,
    note: Option<String>,
}

impl JournalAnnotation {
    #[doc = r" Wraps the metadata owner's normalized tags and note."]
    #[must_use]
    pub const fn new(event_id: Option<String>, tags: Vec<String>, note: Option<String>) -> Self {
        Self {
            event_id,
            tags,
            note,
        }
    }

    #[doc = "Returns the retained source event ID supplied by the metadata owner, when available."]
    #[must_use]
    pub fn event_id(&self) -> Option<&str> {
        self.event_id.as_deref()
    }

    #[doc = r" Returns the tags in the order supplied by the metadata owner."]
    #[must_use]
    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    #[doc = r" Returns the note, if any."]
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    #[doc = r" Returns the tags joined by [`TAG_LIST_SEPARATOR`], as written to the CSV `tags` cell."]
    #[must_use]
    pub fn tag_list(&self) -> String {
        self.tags.join(&TAG_LIST_SEPARATOR.to_string())
    }
}

#[doc = r" A journal paired with the annotation of the same journal identity."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotatedJournal {
    #[doc = r" Validated whole journal."]
    pub journal: clams_ledger::JournalGroup,
    #[doc = r" Annotation looked up for this journal's identity."]
    pub annotation: JournalAnnotation,
}
