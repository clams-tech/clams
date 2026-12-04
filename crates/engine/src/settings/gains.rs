#![doc = "The saved realized-gains policies, each with the instant it takes effect, as text fields of the settings record."]

use clams_ledger::{Timestamp, Zone};
use clams_lots::{
    AveragePeriod, CostMethod, Cutover, CutoverMode, FeePolicy, GainsPolicy, HoldingPeriod,
    LongTermTax, LossDeferral, MatchingRule, PolicyError, PolicySchedule, ReplacementHeld,
    SelectionPolicy, SelectionScope, Threshold,
};
use clams_storage_sqlite::api::StorageError;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub(super) struct StoredGains {
    #[doc = "RFC 3339 instant the policy takes effect; absent only for the first policy."]
    effective_from: Option<String>,
    #[doc = "Cutover transition mode for a later policy; absent on the first policy."]
    cutover_mode: Option<String>,
    method: String,
    undesignated: Option<String>,
    period: Option<String>,
    long_term: Option<String>,
    long_term_tax: Option<String>,
    fee_policy: Option<String>,
    scope: String,
    matching: Vec<String>,
    loss_deferral: Option<StoredDeferral>,
    time_zone: String,
}

impl Default for StoredGains {
    fn default() -> Self {
        Self {
            effective_from: None,
            cutover_mode: None,
            method: String::new(),
            undesignated: None,
            period: None,
            long_term: None,
            long_term_tax: None,
            fee_policy: None,
            scope: String::new(),
            matching: Vec::new(),
            loss_deferral: None,
            time_zone: "UTC".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct StoredDeferral {
    days_before: u16,
    days_after: u16,
    held: String,
    holding_period: String,
}

#[doc = "The schedule as stored entries, the first without an effective instant."]
pub(super) fn encode(schedule: &PolicySchedule) -> Vec<StoredGains> {
    std::iter::once(StoredGains::encode(None, None, schedule.first()))
        .chain(schedule.later().iter().map(|cutover| {
            StoredGains::encode(Some(cutover.at()), Some(cutover.mode()), cutover.policy())
        }))
        .collect()
}

#[doc = "The schedule of stored entries, or none when no policy is saved."]
pub(super) fn decode(stored: &[StoredGains]) -> Result<Option<PolicySchedule>, StorageError> {
    let Some((first, later)) = stored.split_first() else {
        return Ok(None);
    };
    let corrupt =
        |reason: &str| StorageError::Corruption(format!("invalid stored gains policy: {reason}"));
    if first.effective_from.is_some() {
        return Err(corrupt("the first policy has an effective instant"));
    }
    if first.cutover_mode.is_some() {
        return Err(corrupt("the first policy has a cutover mode"));
    }
    let later = later
        .iter()
        .map(|entry| {
            let text = entry
                .effective_from
                .as_deref()
                .ok_or_else(|| corrupt("a later policy has no effective instant"))?;
            let at = Timestamp::parse_from_rfc3339(text).map_err(StorageError::corrupt_because(
                "invalid stored effective instant",
            ))?;
            let mode = entry
                .cutover_mode
                .as_deref()
                .map(str::parse::<CutoverMode>)
                .transpose()
                .map_err(StorageError::corrupt_because("invalid stored cutover mode"))?
                .unwrap_or(CutoverMode::CarryOver);
            Ok(Cutover::new(at, entry.decode()?).with_mode(mode))
        })
        .collect::<Result<Vec<_>, StorageError>>()?;
    PolicySchedule::try_new(first.decode()?, later)
        .map(Some)
        .map_err(StorageError::corrupt_because("invalid stored gains policy"))
}

impl StoredGains {
    fn encode(
        effective_from: Option<Timestamp>,
        cutover_mode: Option<CutoverMode>,
        policy: &GainsPolicy,
    ) -> Self {
        let method = policy.method();
        Self {
            effective_from: effective_from.map(Timestamp::to_rfc3339),
            cutover_mode: cutover_mode.map(|mode| mode.as_str().to_owned()),
            method: method.as_str().to_owned(),
            undesignated: match method {
                CostMethod::SpecificIdentification { undesignated } => {
                    Some(undesignated.as_str().to_owned())
                }
                CostMethod::Select(_)
                | CostMethod::PeriodicAverage(_)
                | CostMethod::PortfolioProportional
                | CostMethod::TaxOptimized { .. }
                | _ => None,
            },
            period: match method {
                CostMethod::PeriodicAverage(period) => Some(period.as_str().to_owned()),
                CostMethod::Select(_)
                | CostMethod::SpecificIdentification { .. }
                | CostMethod::PortfolioProportional
                | CostMethod::TaxOptimized { .. }
                | _ => None,
            },
            long_term: match method {
                CostMethod::TaxOptimized { long_term, .. } => Some(long_term.to_string()),
                CostMethod::Select(_)
                | CostMethod::SpecificIdentification { .. }
                | CostMethod::PeriodicAverage(_)
                | CostMethod::PortfolioProportional
                | _ => None,
            },
            long_term_tax: match method {
                CostMethod::TaxOptimized { long_term_tax, .. } => {
                    Some(long_term_tax.as_str().to_owned())
                }
                CostMethod::Select(_)
                | CostMethod::SpecificIdentification { .. }
                | CostMethod::PeriodicAverage(_)
                | CostMethod::PortfolioProportional
                | _ => None,
            },
            fee_policy: Some(policy.fee_policy().as_str().to_owned()),
            scope: policy.scope().as_str().to_owned(),
            matching: policy
                .matching()
                .iter()
                .map(|rule| rule.as_text())
                .collect(),
            loss_deferral: policy.deferral().map(|deferral| StoredDeferral {
                days_before: deferral.days_before(),
                days_after: deferral.days_after(),
                held: deferral.held().as_str().to_owned(),
                holding_period: deferral.holding_period().as_str().to_owned(),
            }),
            time_zone: policy.time_zone().to_string(),
        }
    }

    fn decode(&self) -> Result<GainsPolicy, StorageError> {
        self.policy()
            .map_err(StorageError::corrupt_because("invalid stored gains policy"))
    }

    fn policy(&self) -> Result<GainsPolicy, PolicyError> {
        let method = match self.method.as_str() {
            "specific_identification" => CostMethod::SpecificIdentification {
                undesignated: selection(required(self.undesignated.as_deref())?)?,
            },
            "periodic_average" => CostMethod::PeriodicAverage(
                required(self.period.as_deref())?.parse::<AveragePeriod>()?,
            ),
            "portfolio_proportional" => CostMethod::PortfolioProportional,
            "tax_optimized" => CostMethod::TaxOptimized {
                long_term: required(self.long_term.as_deref())?.parse::<Threshold>()?,
                long_term_tax: self
                    .long_term_tax
                    .as_deref()
                    .map(str::parse::<LongTermTax>)
                    .transpose()?
                    .unwrap_or(LongTermTax::ReducedRate),
            },
            other => CostMethod::Select(selection(other)?),
        };
        let deferral = self
            .loss_deferral
            .as_ref()
            .map(|deferral| {
                LossDeferral::try_new(
                    deferral.days_before,
                    deferral.days_after,
                    deferral.held.parse::<ReplacementHeld>()?,
                    deferral.holding_period.parse::<HoldingPeriod>()?,
                )
            })
            .transpose()?;
        let time_zone: Zone =
            self.time_zone
                .parse()
                .map_err(
                    |source: clams_ledger::ZoneError| PolicyError::UnknownChoice {
                        kind: "time zone",
                        value: format!("{} ({source})", self.time_zone),
                        choices: "UTC, a signed HH:MM offset or an IANA zone name".to_owned(),
                    },
                )?;
        let policy = GainsPolicy::try_new(
            method,
            self.scope.parse::<SelectionScope>()?,
            self.matching
                .iter()
                .map(|rule| rule.parse::<MatchingRule>())
                .collect::<Result<_, _>>()?,
            deferral,
            time_zone,
        )?;
        match self.fee_policy.as_deref() {
            Some(name) => policy.with_fee_policy(name.parse::<FeePolicy>()?),
            None => Ok(policy),
        }
    }
}

fn required(value: Option<&str>) -> Result<&str, PolicyError> {
    value.ok_or_else(|| PolicyError::UnknownChoice {
        kind: "gains method parameter",
        value: "nothing".to_owned(),
        choices: "the undesignated order, the averaging period or the long-term threshold"
            .to_owned(),
    })
}

fn selection(name: &str) -> Result<SelectionPolicy, PolicyError> {
    name.parse()
        .map_err(|source: clams_lots::LotError| PolicyError::UnknownChoice {
            kind: "selection method",
            value: format!("{name} ({source})"),
            choices: "fifo, lifo, hifo, lofo, average_cost".to_owned(),
        })
}
