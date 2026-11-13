#![doc = r" Retained detail of archived Lightning journalization issues."]

use serde::{Deserialize, Serialize};

use super::super::{ArchivedJournalIssue, archived_model::ArchivedSourceIssueAuthority};

#[doc = r" Archive scope whose rerun may replace an archived issue."]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "scope", content = "authority", rename_all = "snake_case")]
pub enum ArchivedIssueAuthority {
    #[doc = r" Only a root-wide archive replaces the issue."]
    Root,
    #[doc = r" A archive of this exact source scope replaces the issue."]
    Connection(ArchivedSourceIssueAuthority),
}

#[doc = r" An archived Lightning source record that did not post, with its archive authority."]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivedLightningIssue {
    #[doc = r" Archive scope whose rerun may replace the issue."]
    pub authority: ArchivedIssueAuthority,
    #[doc = r" Outcome of the source record."]
    pub outcome: ArchivedJournalIssue,
}
