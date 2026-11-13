#![doc = r" Catalogue mutations and change sets with their validation."]

use super::{
    AccountDefinition, AccountId, AccountUpdate, AssetDefinition, AssetId, BTreeSet,
    BoundedEncoding, ConnectionConfiguration, Deserialize, MAX_CATALOGUE_BYTES,
    MAX_CATALOGUE_CHANGES, MetadataOwnership, MetadataTarget, OnchainSourceDefinition, Serialize,
    StorageError, WatchedSources, account_id, asset_id, invalid, onchain_source_id,
};
use clams_ledger::OnchainSourceId;

mod configuration;
use configuration::configuration_identity;

#[doc = r" Delete behavior is explicit; reparenting and deletion commit atomically."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum AccountChildren {
    #[doc = r" Reject account deletion while it has child definitions."]
    Reject,
    #[doc = r" Reparent each child to the deleted account's parent in the same mutation."]
    ReparentToParent,
}
#[doc = r" One typed catalogue mutation. A put creates the entity or replaces it; a delete requires it to exist."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum CatalogueMutation {
    #[doc = "Selects a live native-fiat asset as the reporting default without changing journal classification."]
    SetReportingCurrency {
        #[doc = "Registered fiat asset in currency units at precision two."]
        #[serde(with = "asset_id")]
        id: AssetId,
    },
    #[doc = r" Creates or replaces one account definition."]
    PutAccount {
        #[doc = r" Complete replacement account definition for the ledger identity."]
        definition: AccountDefinition,
    },
    #[doc = "Updates only the supplied account metadata, merged with the live record in the transaction."]
    UpdateAccount {
        #[doc = "The account identity and its explicit metadata edits."]
        update: AccountUpdate,
    },
    #[doc = r" Removes the active catalogue definition. Historical immutable posting IDs"]
    #[doc = r" and explicit journal adjustments remain valid opaque ledger references;"]
    #[doc = r" callers resolve deleted IDs as historical, uncatalogued accounts."]
    DeleteAccount {
        #[serde(with = "account_id")]
        #[doc = r" Stable ledger account identity to remove from the live catalogue."]
        id: AccountId,
        #[doc = r" Explicit behavior for children of the account being removed."]
        children: AccountChildren,
    },
    #[doc = r" Creates or replaces one asset definition ."]
    PutAsset {
        #[doc = r" Complete replacement asset definition for the ledger identity."]
        definition: AssetDefinition,
    },
    #[doc = r" Removes one asset definition ."]
    DeleteAsset {
        #[serde(with = "asset_id")]
        #[doc = r" Stable ledger asset identity to remove from the live catalogue."]
        id: AssetId,
    },
    #[doc = " Creates or updates one live onchain provider definition."]
    #[doc = ""]
    #[doc = " A source UUID retired by deletion cannot be reactivated within the root;"]
    #[doc = " use a fresh UUID when registering the same endpoint again."]
    PutOnchainSource {
        #[doc = r" Complete source definition, including its typed backend settings."]
        definition: OnchainSourceDefinition,
    },
    #[doc = " Atomically removes a live provider and permanently retires its UUID in this root."]
    #[doc = ""]
    #[doc = " Later puts and logical imports cannot reuse the retired UUID. A new UUID"]
    #[doc = " may refer to the same endpoint, and the retirement is retained by logical restore."]
    DeleteOnchainSource {
        #[serde(with = "onchain_source_id")]
        #[doc = r" Stable onchain source identity to remove and permanently retire."]
        id: OnchainSourceId,
    },
    #[doc = r" Creates or replaces typed settings for one connection ."]
    PutConnectionConfiguration {
        #[doc = r" Complete replacement configuration for the registered connection."]
        configuration: ConnectionConfiguration,
    },
    #[doc = r" Creates or replaces Bitcoin wallet or address settings with the sources they watch."]
    #[doc = r""]
    #[doc = r" The write releases the sources the connection watched before and claims `watched`;"]
    #[doc = r" it fails without changes when another connection already watches any of them."]
    PutWatchedConnectionConfiguration {
        #[doc = r" Complete replacement configuration whose settings watch Bitcoin scripts."]
        configuration: ConnectionConfiguration,
        #[doc = r" Application-computed identities of every script source the settings watch."]
        watched: WatchedSources,
    },
    #[doc = r" Records one successful sync independently from provider checkpoints or configuration revisions."]
    #[doc = r" Replaces shared metadata ownership for one object or journal target."]
    PutMetadataOwnership {
        #[doc = r" Complete replacement owner set for the metadata target."]
        ownership: MetadataOwnership,
    },
}
#[doc = r" Atomic bounded operation."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CatalogueChangeSet {
    #[doc = r" Ordered mutations committed atomically as one bounded catalogue request."]
    pub changes: Vec<CatalogueMutation>,
}
impl CatalogueChangeSet {
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-input or limit errors for empty/excessive mutations or bytes,"]
    #[doc = r" invalid definitions or sync timestamps, or duplicate mutation identities."]
    pub fn validate(&self) -> Result<(), StorageError> {
        if self.changes.is_empty() || self.changes.len() > MAX_CATALOGUE_CHANGES {
            return Err(invalid("catalogue changes must contain 1..=1000 mutations"));
        }
        let mut counter = BoundedEncoding { bytes: 0 };
        let result = serde_json::to_writer(&mut counter, self);
        if counter.bytes > MAX_CATALOGUE_BYTES {
            let maximum = u64::try_from(MAX_CATALOGUE_BYTES).map_err(
                StorageError::invalid_because("catalogue byte bound is not representable"),
            )?;
            let actual = u64::try_from(counter.bytes).map_err(StorageError::invalid_because(
                "catalogue request size is not representable",
            ))?;
            return Err(StorageError::LimitExceeded {
                resource: "catalogue request bytes",
                maximum,
                actual,
            });
        }
        result.map_err(|e| invalid(e.to_string()))?;
        let mut identities = BTreeSet::new();
        for change in &self.changes {
            let (identity, second_identity) = mutation_identities(change)?;
            if !identities.insert(identity)
                || second_identity.is_some_and(|identity| !identities.insert(identity))
            {
                return Err(invalid("duplicate catalogue mutation identity"));
            }
        }
        Ok(())
    }
}

fn mutation_identities(
    change: &CatalogueMutation,
) -> Result<(String, Option<String>), StorageError> {
    match change {
        CatalogueMutation::SetReportingCurrency { .. } => {
            Ok(("reporting-currency".to_owned(), None))
        }
        CatalogueMutation::PutAccount { definition, .. } => {
            definition.to_chart_account()?;
            Ok((format!("account:{}", definition.id), None))
        }
        CatalogueMutation::UpdateAccount { update } => {
            update.validate()?;
            Ok((format!("account:{}", update.id), None))
        }
        CatalogueMutation::DeleteAccount { id, .. } => Ok((format!("account:{id}"), None)),
        CatalogueMutation::PutAsset { definition, .. } => {
            definition.validate()?;
            Ok((format!("asset:{}", definition.id), None))
        }
        CatalogueMutation::DeleteAsset { id, .. } => Ok((format!("asset:{id}"), None)),
        CatalogueMutation::PutOnchainSource { definition, .. } => {
            definition.validate()?;
            Ok((format!("onchain:{}", definition.id), None))
        }
        CatalogueMutation::DeleteOnchainSource { id, .. } => Ok((format!("onchain:{id}"), None)),
        CatalogueMutation::PutConnectionConfiguration { configuration, .. } => {
            configuration_identity(configuration, None)
        }
        CatalogueMutation::PutWatchedConnectionConfiguration {
            configuration,
            watched,
            ..
        } => configuration_identity(configuration, Some(watched)),
        CatalogueMutation::PutMetadataOwnership { ownership, .. } => {
            ownership.validate()?;
            let identity = match &ownership.target {
                MetadataTarget::Object(id) => format!("metadata:object:{id}"),
                MetadataTarget::Event(id) => format!("metadata:journal:{id}"),
            };
            Ok((identity, None))
        }
    }
}

