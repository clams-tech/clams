#![doc = "Owned holdings of digital assets other than Bitcoin, which the proportional portfolio method must value and Clams cannot."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{AccountId, Amount, AssetId, DateTime, EntrySide, Utc};
use clams_storage_sqlite::api::PageLimit;
use clams_storage_sqlite::api::catalogue::{AssetClass, AssetDefinition, AssetReference};
use clams_storage_sqlite::api::journal::{JournalReadLimits, JournalWindow};

use super::types::RealizedGainsError;
use crate::lots::LotsError;
use crate::{EngineJournalRead, EngineRead};

#[doc = r" Owned debits and credits of each digital asset other than Bitcoin, read forward in time"]
#[doc = r" one window between consecutive disposals at a time, so memory scales with the number of"]
#[doc = r" such assets and never with the history."]
pub(super) struct OtherAssets<'read> {
    reader: EngineJournalRead<'read>,
    codes: BTreeMap<AssetId, String>,
    owned: BTreeSet<AccountId>,
    balances: BTreeMap<AssetId, (Amount, Amount)>,
    through: Option<DateTime<Utc>>,
}

#[doc = r" Whether an asset is a digital asset other than Bitcoin: a native network asset or token"]
#[doc = r" that is not Bitcoin-denominated."]
fn is_other_digital(definition: &AssetDefinition) -> bool {
    definition.class != AssetClass::Bitcoin
        && matches!(
            definition.reference,
            Some(AssetReference::Native { .. } | AssetReference::Token { .. })
        )
}

impl<'read> OtherAssets<'read> {
    #[doc = r" Tracks the registered digital assets other than Bitcoin in `owned` accounts, or returns"]
    #[doc = r" `None` when none is registered."]
    pub(super) fn load(
        read: &'read EngineRead<'_>,
        owned: &BTreeSet<AccountId>,
        read_limits: JournalReadLimits,
    ) -> Result<Option<Self>, RealizedGainsError> {
        let mut codes = BTreeMap::new();
        let mut cursor = None;
        loop {
            let page = read
                .assets(cursor.as_ref(), PageLimit::default())
                .map_err(LotsError::from)?;
            for record in page.items {
                if is_other_digital(&record.definition) {
                    codes.insert(record.definition.id, record.definition.code);
                }
            }
            cursor = page.next;
            if cursor.is_none() {
                break;
            }
        }
        if codes.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            reader: EngineJournalRead::open(read, read_limits).map_err(LotsError::from)?,
            codes,
            owned: owned.clone(),
            balances: BTreeMap::new(),
            through: None,
        }))
    }

    #[doc = r" The code of a digital asset other than Bitcoin that owned accounts hold just before"]
    #[doc = r" `at`, if any. Calls must come in nondecreasing time order."]
    pub(super) fn held_before(
        &mut self,
        at: DateTime<Utc>,
    ) -> Result<Option<&str>, RealizedGainsError> {
        let Some(time_to) = at.checked_sub_signed(chrono::TimeDelta::nanoseconds(1)) else {
            return Ok(None);
        };
        let time_from = match self.through {
            Some(through) if through >= time_to => return Ok(self.held()),
            Some(through) => through.checked_add_signed(chrono::TimeDelta::nanoseconds(1)),
            None => None,
        };
        let movements = self
            .reader
            .window_movements(&JournalWindow { time_from, time_to })
            .map_err(LotsError::from)?;
        self.through = Some(time_to);
        for movement in movements {
            if !self.owned.contains(&movement.account_id)
                || !self.codes.contains_key(&movement.asset_id)
            {
                continue;
            }
            let zero = Amount::zero(movement.amount.precision())?;
            let (debits, credits) = self
                .balances
                .entry(movement.asset_id)
                .or_insert((zero, zero));
            match movement.side {
                EntrySide::Debit => *debits = debits.checked_add(movement.amount)?,
                EntrySide::Credit => *credits = credits.checked_add(movement.amount)?,
            }
        }
        Ok(self.held())
    }

    fn held(&self) -> Option<&str> {
        self.balances
            .iter()
            .find(|(_, (debits, credits))| debits.value() > credits.value())
            .and_then(|(asset, _)| self.codes.get(asset))
            .map(String::as_str)
    }
}
