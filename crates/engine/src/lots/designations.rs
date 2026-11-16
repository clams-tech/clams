#![doc = "Reads and edits lot designations through the storage owner, and states them for the gains ledger."]

use std::collections::BTreeMap;

use clams_ledger::{Amount, DateTime, Utc};
use clams_lots::realized_gains::DisposalLeg;
use clams_lots::{Designation, EventId, PolicyError};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::lot_designations::{DesignationLeg, LotDesignation};

use crate::{Engine, EngineRead};

impl EngineRead<'_> {
    #[doc = "Every saved lot designation, ordered by disposal lot identity and leg."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid stored designations or storage failures."]
    pub fn lot_designations(&self) -> Result<Vec<LotDesignation>, StorageError> {
        self.view().lot_designations()
    }
}

impl Engine {
    #[doc = "Replaces one disposal leg's designation in one transaction and returns the replaced one."]
    #[doc = "Lots are checked against the journals when a specific-identification report applies it."]
    #[doc = "# Errors"]
    #[doc = "Rejects malformed designations and returns storage failures without durable changes."]
    pub fn set_lot_designation(
        &mut self,
        designation: &LotDesignation,
        dry_run: bool,
    ) -> Result<Option<LotDesignation>, StorageError> {
        policy(designation).map_err(|error| StorageError::InvalidInput(error.to_string()))?;
        self.store.set_lot_designation(designation, dry_run)
    }

    #[doc = "Removes one disposal leg's designation and returns it, or absent when none was saved."]
    #[doc = "# Errors"]
    #[doc = "Returns storage failures without durable changes."]
    pub fn delete_lot_designation(
        &mut self,
        disposal_lot_id: &str,
        leg: DesignationLeg,
        dry_run: bool,
    ) -> Result<Option<LotDesignation>, StorageError> {
        self.store
            .delete_lot_designation(disposal_lot_id, leg, dry_run)
    }
}

#[doc = "When each designated disposal leg's designation was recorded, by disposal lot identity and leg."]
pub(super) type DesignatedTimes = BTreeMap<(EventId, DisposalLeg), DateTime<Utc>>;

#[doc = "The lot library's validated form of one saved designation."]
pub(super) fn policy(designation: &LotDesignation) -> Result<Designation, PolicyError> {
    let identity = |text: &str| EventId::try_new(text).map_err(PolicyError::InvalidLotIdentity);
    let lots = designation
        .lots
        .iter()
        .map(|lot| {
            Ok((
                identity(&lot.acquisition_lot_id)?,
                Amount::from_msats(lot.quantity_msats),
            ))
        })
        .collect::<Result<Vec<_>, PolicyError>>()?;
    Designation::try_new(
        identity(&designation.disposal_lot_id)?,
        match designation.leg {
            DesignationLeg::Principal => DisposalLeg::Principal,
            DesignationLeg::Fee => DisposalLeg::Fee,
        },
        lots,
    )
}
