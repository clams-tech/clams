#![doc = "Reads and edits lot designations through the storage owner, and states them for the gains ledger."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::Timestamp;
use clams_lots::realized_gains::DisposalLeg;
use clams_lots::{Designation, EventId, PolicyError};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::lot_designations::{DesignationLeg, LotDesignation};

use crate::{Engine, EngineRead, WriteMode};

#[doc = "Whether a saved lot designation's referenced disposal and acquisition journals exist in the published generation."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LotDesignationHealth {
    #[doc = "Every referenced disposal and acquisition journal is present in the published generation."]
    Active,
    #[doc = "At least one referenced journal is absent from the published generation."]
    Orphaned {
        #[doc = "Whether the disposal lot's journal is missing."]
        missing_disposal: bool,
        #[doc = "Acquisition lot IDs whose journals are missing."]
        missing_acquisitions: Vec<String>,
    },
    #[doc = "No published journal generation exists yet to check the designation against."]
    Unchecked,
}

#[doc = "One saved lot designation paired with its health against the published journal generation."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LotDesignationStatus {
    #[doc = "Saved designation record."]
    pub designation: LotDesignation,
    #[doc = "Whether its referenced journals currently exist."]
    pub health: LotDesignationHealth,
}

impl EngineRead<'_> {
    #[doc = "Every saved lot designation, ordered by disposal lot identity and leg."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns invalid stored designations or storage failures."]
    pub fn lot_designations(&self) -> Result<Vec<LotDesignation>, StorageError> {
        self.view().lot_designations()
    }

    #[doc = "Every saved lot designation with its attachment status against the published journals."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns invalid stored designations or storage failures."]
    pub fn lot_designation_statuses(&self) -> Result<Vec<LotDesignationStatus>, StorageError> {
        let designations = self.view().lot_designations()?;
        if designations.is_empty() {
            return Ok(Vec::new());
        }
        if self.active_generation()?.is_none() {
            return Ok(designations
                .into_iter()
                .map(|designation| LotDesignationStatus {
                    designation,
                    health: LotDesignationHealth::Unchecked,
                })
                .collect());
        }
        let mut journals = BTreeSet::new();
        for designation in &designations {
            journals.insert(base_journal_id(&designation.disposal_lot_id));
            for lot in &designation.lots {
                journals.insert(base_journal_id(&lot.acquisition_lot_id));
            }
        }
        let lookup: Vec<&str> = journals.into_iter().collect();
        let present = self.view().existing_journal_ids(&lookup)?;
        Ok(designations
            .into_iter()
            .map(|designation| {
                let missing_disposal =
                    !present.contains(base_journal_id(&designation.disposal_lot_id));
                let missing_acquisitions: Vec<String> = designation
                    .lots
                    .iter()
                    .filter(|lot| !present.contains(base_journal_id(&lot.acquisition_lot_id)))
                    .map(|lot| lot.acquisition_lot_id.clone())
                    .collect();
                let health = if !missing_disposal && missing_acquisitions.is_empty() {
                    LotDesignationHealth::Active
                } else {
                    LotDesignationHealth::Orphaned {
                        missing_disposal,
                        missing_acquisitions,
                    }
                };
                LotDesignationStatus {
                    designation,
                    health,
                }
            })
            .collect())
    }
}

#[doc = "Extracts the owning journal ID from a lot ID (`<journal_id> NNNN`, with optional `~...` piece suffix)."]
fn base_journal_id(lot_id: &str) -> &str {
    let without_piece = lot_id.split_once('~').map_or(lot_id, |(prefix, _)| prefix);
    if let Some((prefix, suffix)) = without_piece.rsplit_once(' ')
        && suffix.len() == 4
        && suffix.bytes().all(|byte| byte.is_ascii_digit())
    {
        return prefix;
    }
    without_piece
}

impl Engine {
    #[doc = "Replaces one disposal leg's designation in one transaction and returns the replaced one."]
    #[doc = "Lots are checked against the journals when a specific-identification report applies it."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects malformed designations and returns storage failures without durable changes."]
    pub fn set_lot_designation(
        &mut self,
        designation: &LotDesignation,
        mode: WriteMode,
    ) -> Result<Option<LotDesignation>, StorageError> {
        policy(designation).map_err(|error| StorageError::InvalidInput(error.to_string()))?;
        self.store.set_lot_designation(designation, mode)
    }

    #[doc = "Removes one disposal leg's designation and returns it, or absent when none was saved."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns storage failures without durable changes."]
    pub fn delete_lot_designation(
        &mut self,
        disposal_lot_id: &str,
        leg: DesignationLeg,
        mode: WriteMode,
    ) -> Result<Option<LotDesignation>, StorageError> {
        self.store
            .delete_lot_designation(disposal_lot_id, leg, mode)
    }
}

#[doc = "When each designated disposal leg's designation was recorded, by disposal lot identity and leg."]
pub(super) type DesignatedTimes = BTreeMap<(EventId, DisposalLeg), Timestamp>;

#[doc = "The lot library's validated form of one saved designation."]
pub(super) fn policy(designation: &LotDesignation) -> Result<Designation, PolicyError> {
    let identity = |text: &str| EventId::try_new(text).map_err(PolicyError::InvalidLotIdentity);
    let lots = designation
        .lots
        .iter()
        .map(|lot| Ok((identity(&lot.acquisition_lot_id)?, lot.quantity)))
        .collect::<Result<Vec<_>, PolicyError>>()?;
    Designation::try_new(
        identity(&designation.disposal_lot_id)?,
        match designation.leg {
            DesignationLeg::Principal => DisposalLeg::Principal,
            DesignationLeg::Fee => DisposalLeg::Fee,
            _ => {
                identity("")?;
                DisposalLeg::Principal
            }
        },
        lots,
    )
}
