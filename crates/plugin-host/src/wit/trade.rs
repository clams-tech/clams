#![doc = r" Host-side bindings for the connector v2 results that carry exchange fills."]

use wasmtime::component::{ComponentType, Lift};

use super::{Activity, ManagedAccount, Outcome, PageOutput};

#[doc = r" `connector.quantity`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Quantity {
    pub(crate) asset: String,
    pub(crate) amount: String,
}

#[doc = r" `connector.charge`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Charge {
    pub(crate) id: String,
    pub(crate) quantity: Quantity,
    pub(crate) rebate: bool,
}

#[doc = r" `connector.trade`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Trade {
    #[component(name = "settled-at")]
    pub(crate) settled_at: i64,
    pub(crate) sold: Quantity,
    pub(crate) bought: Quantity,
    pub(crate) charge: Option<Charge>,
}

#[doc = r" `connector.outcome` in connector v2."]
#[derive(ComponentType, Lift)]
#[component(variant)]
pub(crate) enum OutcomeV2 {
    #[component(name = "activity")]
    Activity(Activity),
    #[component(name = "archive-only")]
    ArchiveOnly,
    #[component(name = "delete")]
    Delete,
    #[component(name = "trade")]
    Trade(Trade),
}

impl From<Outcome> for OutcomeV2 {
    fn from(value: Outcome) -> Self {
        match value {
            Outcome::Activity(activity) => Self::Activity(activity),
            Outcome::ArchiveOnly => Self::ArchiveOnly,
            Outcome::Delete => Self::Delete,
        }
    }
}

#[doc = r" `connector.item` in connector v2."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct ItemV2 {
    #[component(name = "provider-id")]
    pub(crate) provider_id: String,
    pub(crate) record: Vec<u8>,
    pub(crate) outcome: OutcomeV2,
}

#[doc = r" `connector.page-output` in connector v2."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct PageOutputV2 {
    pub(crate) accounts: Vec<ManagedAccount>,
    pub(crate) items: Vec<ItemV2>,
    pub(crate) cursor: Vec<u8>,
    pub(crate) done: bool,
    #[component(name = "full-resync-required")]
    pub(crate) full_resync_required: bool,
}

impl From<PageOutput> for PageOutputV2 {
    fn from(value: PageOutput) -> Self {
        Self {
            accounts: value.accounts,
            items: value
                .items
                .into_iter()
                .map(|item| ItemV2 {
                    provider_id: item.provider_id,
                    record: item.record,
                    outcome: item.outcome.into(),
                })
                .collect(),
            cursor: value.cursor,
            done: value.done,
            full_resync_required: value.full_resync_required,
        }
    }
}
