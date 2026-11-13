#![doc = r" Decides whether an onchain source label can reach storage."]

use crate::{CatalogueWriteError, EngineRead};
use clams_storage_sqlite::api::catalogue::OnchainSourceDefinition;

impl EngineRead<'_> {
    #[doc = r" Rejects a definition whose label another live onchain source already uses."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`CatalogueWriteError::LabelTaken`] naming the holder, and storage errors"]
    #[doc = r" when the catalogue cannot be read."]
    pub fn require_onchain_label_free(
        &self,
        definition: &OnchainSourceDefinition,
    ) -> Result<(), CatalogueWriteError> {
        match self.view().onchain_source_by_label(&definition.label)? {
            Some(holder) if holder.definition.id != definition.id => {
                Err(CatalogueWriteError::LabelTaken {
                    label: definition.label.clone(),
                    owner: holder.definition.id,
                })
            }
            _ => Ok(()),
        }
    }
}
