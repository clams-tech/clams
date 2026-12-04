#![doc = "Saved lot selection, gains policy and proxy choices, using the existing currency and Bitcoin asset owners."]

mod gains;

use crate::{Engine, EngineRead};
use clams_ledger::Revision;
use clams_lots::{PolicySchedule, SelectionPolicy};
use clams_source::proxy::TorProxy;
use clams_storage_sqlite::api::{
    SETTING_VERSION, SettingRecord, StorageError,
    catalogue::{AssetDefinition, CatalogueChangeSet, CatalogueMutation},
    next_revision,
};
use serde::{Deserialize, Serialize};

const SETTINGS_RECORD: &str = "settings";

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct StoredSettingsV1 {
    method: Option<String>,
    gains: Vec<gains::StoredGains>,
    tor_proxy: Option<String>,
}

#[doc = "Saved per-book choices; omitted fields retain the existing FIFO default."]
#[non_exhaustive]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Settings {
    #[doc = "Explicit lot method, or absent to use FIFO."]
    pub method: Option<SelectionPolicy>,
    #[doc = "Explicit realized-gains policies by the instant each takes effect, or absent to select"]
    #[doc = "lots by the lot method."]
    pub gains: Option<PolicySchedule>,
    #[doc = "Validated SOCKS5 proxy for onion targets, or absent for direct clearnet connections."]
    pub tor_proxy: Option<TorProxy>,
}

impl Settings {
    #[doc = "Creates empty settings with all choices unset."]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            method: None,
            gains: None,
            tor_proxy: None,
        }
    }

    #[doc = "Sets the explicit lot selection method."]
    #[must_use]
    pub const fn with_method(mut self, method: Option<SelectionPolicy>) -> Self {
        self.method = method;
        self
    }

    #[doc = "Sets the explicit realized-gains policy schedule."]
    #[must_use]
    pub fn with_gains(mut self, gains: Option<PolicySchedule>) -> Self {
        self.gains = gains;
        self
    }

    #[doc = "Sets the validated SOCKS5 Tor proxy."]
    #[must_use]
    pub fn with_tor_proxy(mut self, tor_proxy: Option<TorProxy>) -> Self {
        self.tor_proxy = tor_proxy;
        self
    }

    #[doc = "The lot method these settings select: the explicit choice, or the FIFO default when none is saved."]
    #[must_use]
    pub fn effective_method(&self) -> SelectionPolicy {
        self.method.unwrap_or(SelectionPolicy::Fifo)
    }

    #[doc = "The realized-gains policies these settings select: the saved ones, or else the lot method"]
    #[doc = "over the whole pool for the whole history."]
    #[must_use]
    pub fn effective_gains(&self) -> PolicySchedule {
        self.gains
            .clone()
            .unwrap_or_else(|| clams_lots::GainsPolicy::from(self.effective_method()).into())
    }
}

fn load(read: &EngineRead<'_>) -> Result<(Settings, Option<SettingRecord>), StorageError> {
    let Some(record) = read.setting(SETTINGS_RECORD)? else {
        return Ok((Settings::default(), None));
    };
    if record.version != SETTING_VERSION {
        return Err(StorageError::UnsupportedFormat {
            component: "settings",
            version: record.version,
        });
    }
    let stored: StoredSettingsV1 = record.decode_json()?;
    let settings = Settings {
        method: stored
            .method
            .as_deref()
            .map(str::parse)
            .transpose()
            .map_err(StorageError::corrupt_because("invalid stored lot method"))?,
        gains: gains::decode(&stored.gains)?,
        tor_proxy: stored
            .tor_proxy
            .as_deref()
            .map(TorProxy::parse)
            .transpose()
            .map_err(StorageError::corrupt_because("invalid stored Tor proxy"))?,
    };
    Ok((settings, Some(record)))
}

impl EngineRead<'_> {
    #[doc = "Reads book settings from this committed snapshot; missing preferences use the existing defaults."]
    #[doc = "# Errors"]
    #[doc = "Returns unsupported or invalid stored settings and database failures."]
    pub fn settings(&self) -> Result<Settings, StorageError> {
        Ok(load(self)?.0)
    }

    #[doc = "Uses an explicit lot method before the saved choice, then the existing FIFO default."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid settings or database failures when a saved choice is needed."]
    pub fn lot_method(
        &self,
        explicit: Option<SelectionPolicy>,
    ) -> Result<SelectionPolicy, StorageError> {
        match explicit {
            Some(method) => Ok(method),
            None => Ok(self.settings()?.effective_method()),
        }
    }
}

impl Engine {
    #[doc = "Saves the supplied preferences and selects or creates the supplied reporting fiat in one commit."]
    #[doc = "An existing currency definition is retained."]
    #[doc = "Identical choices write nothing. Fiat and basis remain owned by the root's reporting-currency selection."]
    #[doc = "Returns whether anything was written."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid asset choices without changes, or returns settings encoding and database failures."]
    pub fn set_settings(
        &mut self,
        settings: &Settings,
        currency: Option<&AssetDefinition>,
    ) -> Result<bool, StorageError> {
        let read = self.read()?;
        let (previous, record) = load(&read)?;
        let root = read.root_info()?;
        let mut changes = Vec::new();
        if let Some(currency) = currency {
            if read.asset(currency.id)?.is_none() {
                changes.push(CatalogueMutation::PutAsset {
                    definition: currency.clone(),
                });
            }
            if root.reporting_currency != Some(currency.id) {
                changes.push(CatalogueMutation::SetReportingCurrency { id: currency.id });
            }
        }
        let next_settings = if previous == *settings {
            Vec::new()
        } else {
            let stored = StoredSettingsV1 {
                method: settings.method.map(|method| method.as_str().to_owned()),
                gains: settings
                    .gains
                    .as_ref()
                    .map(gains::encode)
                    .unwrap_or_default(),
                tor_proxy: settings.tor_proxy.as_ref().map(ToString::to_string),
            };
            let revision = next_revision(record.map_or(Revision(0), |record| record.revision))?;
            vec![SettingRecord::from_json(
                SETTINGS_RECORD,
                SETTING_VERSION,
                revision,
                &stored,
            )?]
        };
        drop(read);
        let catalogue = (!changes.is_empty()).then_some(CatalogueChangeSet { changes });
        let writes = catalogue.is_some() || !next_settings.is_empty();
        if writes {
            self.store
                .apply_settings(catalogue.as_ref(), &next_settings)?;
        }
        Ok(writes)
    }
}
