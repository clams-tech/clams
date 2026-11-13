#![doc = r" Metadata ownership targets and their validation."]

use super::{
    ConnectionId, Deserialize, MAX_METADATA_OWNERS, Revision, Serialize, StorageError,
    connection_ids, invalid, revision, text,
};

#[doc = r" Domain metadata identity to delete when its last explicit owner disappears."]
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum MetadataTarget {
    #[doc = r" Metadata attached to an application object identity."]
    Object(String),
    #[doc = r" Metadata attached to a ledger journal identity."]
    Event(String),
}
#[doc = r" Explicit ownership for existing object or event metadata."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MetadataOwnership {
    #[doc = r" Object or journal whose existing metadata is owned by this record."]
    pub target: MetadataTarget,
    #[doc = r" Positive per-target revision, stored as given; callers set it to the successor of the revision they read."]
    pub revision: Revision,
    #[doc = r" Nonempty, strictly ordered set. Shared surviving owners retain the metadata."]
    #[serde(with = "connection_ids")]
    pub owners: Vec<ConnectionId>,
}
impl MetadataOwnership {
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input errors for invalid target/owner identities, zero/out-of-range revisions, or an empty, excessive, or non-unique owner set."]
    pub fn validate(&self) -> Result<(), StorageError> {
        match &self.target {
            MetadataTarget::Object(id) => text("metadata object id", id, 1024)?,
            MetadataTarget::Event(id) => {
                clams_source::EventId::new(id).map_err(|e| invalid(e.to_string()))?;
            }
        }
        if self.owners.is_empty()
            || self.owners.len() > MAX_METADATA_OWNERS
            || self.owners.windows(2).any(|pair| {
                pair.first()
                    .zip(pair.get(1))
                    .is_some_and(|(left, right)| left >= right)
            })
        {
            return Err(invalid(
                "metadata ownership requires bounded, sorted unique owners",
            ));
        }
        revision(self.revision)
    }
}
