#![doc = r" Registers one catalogue asset, naming the asset that already holds its code or reference."]

use crate::{CatalogueCommit, CatalogueWriteError, Engine, EngineRead};
use clams_ledger::AssetId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::catalogue::{
    AssetDefinition, AssetReference, CatalogueChangeSet, CatalogueMutation,
};
use std::fmt;

#[doc = r" Another catalogue asset already holds the code or a reference being registered."]
#[doc = r""]
#[doc = r" Asset codes are unique across every network, and each native, fiat, or token"]
#[doc = r" reference belongs to one asset. The message names the asset that holds it."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetIdentityConflict {
    claim: Claim,
    owner: AssetId,
    owner_code: String,
    owner_reference: Option<AssetReference>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Claim {
    Code,
    Reference(AssetReference),
}

impl AssetIdentityConflict {
    #[doc = r" The asset that already holds the code or reference."]
    #[must_use]
    pub const fn owner(&self) -> AssetId {
        self.owner
    }

    #[doc = r" The code of the asset that already holds the code or reference."]
    #[must_use]
    pub fn owner_code(&self) -> &str {
        &self.owner_code
    }

    #[doc = r" The primary reference of the asset that already holds the code or reference."]
    #[must_use]
    pub fn owner_reference(&self) -> Option<&AssetReference> {
        self.owner_reference.as_ref()
    }

    #[doc = r" The conflicting reference, or `None` when the asset code conflicts."]
    #[must_use]
    pub const fn reference(&self) -> Option<&AssetReference> {
        match &self.claim {
            Claim::Code => None,
            Claim::Reference(reference) => Some(reference),
        }
    }
}

impl fmt::Display for AssetIdentityConflict {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let owner = self.owner;
        let code = &self.owner_code;
        match &self.claim {
            Claim::Code => write!(
                formatter,
                "asset code {code} is already used by asset {owner}; choose another code"
            ),
            Claim::Reference(reference) => write!(
                formatter,
                "{} is already registered as asset {owner} with code {code}",
                Described(reference)
            ),
        }
    }
}

impl std::error::Error for AssetIdentityConflict {}

struct Described<'reference>(&'reference AssetReference);

impl fmt::Display for Described<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            AssetReference::Fiat { code } => write!(formatter, "fiat {code}"),
            AssetReference::Native { network, symbol } => {
                write!(formatter, "native {symbol} on network {network}")
            }
            AssetReference::Token { network, identity } => {
                write!(formatter, "token {identity} on network {network}")
            }
            _ => write!(formatter, "other asset reference"),
        }
    }
}

#[doc = r" Why one asset registration was rejected."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum AssetRegistrationError {
    #[doc = r" Another asset already holds the code or a reference."]
    #[error(transparent)]
    Conflict(#[from] Box<AssetIdentityConflict>),
    #[doc = r" The catalogue write failed."]
    #[error(transparent)]
    Write(#[from] CatalogueWriteError),
    #[doc = r" The definition is invalid or the catalogue could not be read."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

impl Engine {
    #[doc = r" Atomically creates or replaces one asset definition, or under [`CatalogueCommit::Preview`] validates it"]
    #[doc = r" without storing, and returns the root revision committed or that would commit and whether it changes."]
    #[doc = r""]
    #[doc = r" The committed catalogue is read first so a code or reference held by another"]
    #[doc = r" asset is rejected by name; the storage uniqueness rule remains the atomic guard."]
    #[doc = r" A definition equal to the stored one writes nothing and returns the current root revision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`AssetRegistrationError::Conflict`] when another asset holds the code or a"]
    #[doc = r" reference, and storage errors for invalid definitions or backend failures."]
    pub fn put_asset(
        &mut self,
        definition: &AssetDefinition,
        commit: CatalogueCommit,
    ) -> Result<(Revision, bool), AssetRegistrationError> {
        definition.validate()?;
        let read = self.read()?;
        let existing = read.asset(definition.id)?;
        if let Some(existing) = &existing
            && existing.definition.is_native_bitcoin()
            && definition.code != AssetDefinition::BITCOIN_CODE
        {
            return Err(StorageError::InvalidInput(
                "Bitcoin's catalogue code is fixed; edit only its label or display precision"
                    .to_owned(),
            )
            .into());
        }
        if existing.is_some_and(|existing| existing.definition == *definition) {
            return Ok((read.root_info()?.data_revision, false));
        }
        require_unheld(&read, definition)?;
        drop(read);
        let changes = CatalogueChangeSet {
            changes: vec![CatalogueMutation::PutAsset {
                definition: definition.clone(),
            }],
        };
        let revision = match commit {
            CatalogueCommit::Apply => self.apply_catalogue(&changes)?,
            CatalogueCommit::Preview => self.preview_catalogue(&changes)?,
        };
        Ok((revision, true))
    }
}

fn require_unheld(
    read: &EngineRead<'_>,
    definition: &AssetDefinition,
) -> Result<(), AssetRegistrationError> {
    if let Some(owner) = read.asset_by_code(&definition.code)?
        && owner.definition.id != definition.id
    {
        return Err(conflict(Claim::Code, owner.definition).into());
    }
    let references = definition.reference.iter().chain(&definition.aliases);
    for reference in references {
        if let Some(owner) = read.asset_by_reference(reference)?
            && owner.definition.id != definition.id
        {
            return Err(conflict(Claim::Reference(reference.clone()), owner.definition).into());
        }
    }
    Ok(())
}

fn conflict(claim: Claim, owner: AssetDefinition) -> Box<AssetIdentityConflict> {
    Box::new(AssetIdentityConflict {
        claim,
        owner: owner.id,
        owner_code: owner.code,
        owner_reference: owner.reference,
    })
}
