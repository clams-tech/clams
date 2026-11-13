#![doc = r" The generation published by a journal publication."]

use crate::api::journal::ArtifactCoverage;

use super::{Deserialize, Generation, Revision, Serialize};

#[doc = r" Published immutable projection generation."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PublishedGeneration {
    #[doc = r" Monotonic generation assigned at publication."]
    pub generation: Generation,
    #[doc = r" Input revision represented by this generation."]
    pub covered_revision: Revision,
    #[doc = r" Chart and asset catalogue revision the journals were built against."]
    pub chart_revision: Revision,
    #[doc = r" Version of the code and rules that built the journals."]
    pub code_version: String,
    #[doc = r" Completeness of the source scope the journals represent."]
    pub coverage: ArtifactCoverage,
    #[doc = r" Durable issues associated with the build."]
    pub issue_count: u64,
    #[doc = r" Journal groups in this generation."]
    pub journal_count: u64,
    #[doc = r" Posting rows in this generation."]
    pub row_count: u64,
}
