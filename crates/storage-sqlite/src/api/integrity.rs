#![doc = r" The integrity inspection report."]

use super::{Deserialize, Revision, Serialize};

#[doc = r" Result of one integrity inspection."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct IntegrityReport {
    #[doc = r" Root revision inspected."]
    pub data_revision: Revision,
    #[doc = r" Referential/invariant problems. Empty means the check passed."]
    pub issues: Vec<String>,
}
