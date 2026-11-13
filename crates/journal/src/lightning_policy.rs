#![doc = "Explicit fee attribution and beneficial operating-capital choices for Lightning accounting."]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[doc = "Per-connection choices; omitted fees use legacy defaults and omitted capital uses owned Lightning assets and claims."]
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct LightningProfitabilityPolicy {
    #[doc = "Fee treatment keyed by the existing Lightning or channel activity name."]
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fees: BTreeMap<String, FeeUse>,
    #[doc = "Whether this connection's Lightning assets and claims are beneficially owned operating capital."]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capital: Option<CapitalUse>,
}

#[doc = "The user's explicit attribution of fees for one activity."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FeeUse {
    #[doc = "A cost of operating this node, including a rebalance."]
    Operating,
    #[doc = "An ordinary outgoing payment fee, outside node operating profit."]
    OrdinaryPayment,
    #[doc = "Attributed outside this node's operations."]
    OutOfScope,
}

#[doc = "The user's beneficial ownership and deployment choice for Lightning capital."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CapitalUse {
    #[doc = "Lightning assets and claims are beneficially owned capital deployed in this node."]
    OwnedOperatingCapital,
    #[doc = "Lightning assets and claims are outside this node's operating capital."]
    OutsideOperatingCapital,
}

impl LightningProfitabilityPolicy {
    #[doc = "Validates fee activity selectors supplied in a connection policy."]
    #[doc = "# Errors"]
    #[doc = "Rejects unknown activities and activities outside Lightning or channel accounting."]
    pub fn validate(&self) -> Result<(), String> {
        for name in self.fees.keys() {
            let activity: crate::ActivityKind = name
                .parse()
                .map_err(|error: crate::ActivityKindError| error.to_string())?;
            if !matches!(
                activity,
                crate::ActivityKind::Lightning(_) | crate::ActivityKind::Channel(_)
            ) {
                return Err(format!(
                    "lightning_profitability fee activity {name} is outside Lightning and channel accounting; remove it"
                ));
            }
        }
        Ok(())
    }
}
