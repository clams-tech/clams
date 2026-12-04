#![doc = r" Host-side mirror of the `clams:connector` WIT world in `wit/connector.wit`; wasmtime checks these shapes against the plugin's exports and imports when it binds them."]

use wasmtime::component::{ComponentType, Lift, Lower};

use crate::manifest::{
    OptionValue as HostOptionValue, PluginOption as HostPluginOption, PluginVersion,
};

#[doc = r" The import interface the host provides for `version`."]
pub(crate) fn http_interface(version: PluginVersion) -> String {
    format!("clams:connector/http@{version}")
}

#[doc = r" The export interface every connector plugin provides for `version`."]
pub(crate) fn connector_interface(version: PluginVersion) -> String {
    format!("clams:connector/connector@{version}")
}

#[doc = r" `http.request`: one HTTP request a plugin asks the host to send."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) url: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

#[doc = r" `http.response`: the bounded response the host returns to the plugin."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct Response {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

#[doc = r" `connector.mode`."]
#[derive(ComponentType, Lower, Clone, Copy)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum Mode {
    #[component(name = "full")]
    Full,
    #[component(name = "incremental")]
    Incremental,
}

#[doc = r" `connector.account-kind`."]
#[derive(ComponentType, Lift, Clone, Copy, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum AccountKind {
    #[component(name = "deposit")]
    Deposit,
    #[component(name = "credit")]
    Credit,
}

#[doc = r" `connector.effect`."]
#[derive(ComponentType, Lift, Clone, Copy, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum Effect {
    #[component(name = "increase")]
    Increase,
    #[component(name = "decrease")]
    Decrease,
}

#[doc = r" `connector.side`."]
#[derive(ComponentType, Lift, Clone, Copy, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum Side {
    #[component(name = "debit")]
    Debit,
    #[component(name = "credit")]
    Credit,
}

#[doc = r" `connector.managed-account`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct ManagedAccount {
    #[component(name = "provider-key")]
    pub(crate) provider_key: String,
    pub(crate) kind: AccountKind,
    pub(crate) label: Option<String>,
}

#[doc = r" `connector.account-target`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct AccountTarget {
    #[component(name = "provider-key")]
    pub(crate) provider_key: String,
    pub(crate) kind: AccountKind,
}

#[doc = r" `connector.unclassified-target`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct UnclassifiedTarget {
    #[component(name = "source-kind")]
    pub(crate) source_kind: Option<String>,
    #[component(name = "increases-on")]
    pub(crate) increases_on: Side,
}

#[doc = r" `connector.target`."]
#[derive(ComponentType, Lift)]
#[component(variant)]
pub(crate) enum Target {
    #[component(name = "managed-account")]
    ManagedAccount(AccountTarget),
    #[component(name = "income")]
    Income(Option<String>),
    #[component(name = "expense")]
    Expense(Option<String>),
    #[component(name = "fee")]
    Fee(Option<String>),
    #[component(name = "transfer-clearing")]
    TransferClearing(String),
    #[component(name = "unclassified")]
    Unclassified(UnclassifiedTarget),
}

#[doc = r" `connector.leg`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Leg {
    pub(crate) id: String,
    pub(crate) target: Target,
    pub(crate) effect: Effect,
    pub(crate) amount: String,
    #[component(name = "instrument-ref")]
    pub(crate) instrument_ref: Option<String>,
}

#[doc = r" `connector.activity`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Activity {
    #[component(name = "occurred-at-millis")]
    pub(crate) occurred_at_millis: i64,
    pub(crate) asset: String,
    pub(crate) description: Option<String>,
    pub(crate) legs: Vec<Leg>,
}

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
    #[component(name = "settled-at-millis")]
    pub(crate) settled_at_millis: i64,
    pub(crate) sold: Quantity,
    pub(crate) bought: Quantity,
    pub(crate) charges: Vec<Charge>,
    pub(crate) network: Option<String>,
    #[component(name = "managed-account")]
    pub(crate) managed_account: Option<String>,
}

#[doc = r" `connector.transfer-direction`."]
#[derive(ComponentType, Lift, Clone, Copy, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum TransferDirection {
    #[component(name = "deposit")]
    Deposit,
    #[component(name = "withdrawal")]
    Withdrawal,
}

#[doc = r" `connector.transfer`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Transfer {
    #[component(name = "settled-at-millis")]
    pub(crate) settled_at_millis: i64,
    pub(crate) direction: TransferDirection,
    pub(crate) asset: String,
    pub(crate) principal: String,
    pub(crate) fees: Vec<Charge>,
    pub(crate) network: Option<String>,
    #[component(name = "managed-account")]
    pub(crate) managed_account: Option<String>,
    pub(crate) txid: Option<String>,
    #[component(name = "payment-hash")]
    pub(crate) payment_hash: Option<String>,
}

#[doc = r" `connector.outcome`."]
#[derive(ComponentType, Lift)]
#[component(variant)]
pub(crate) enum Outcome {
    #[component(name = "activity")]
    Activity(Activity),
    #[component(name = "archive-only")]
    ArchiveOnly,
    #[component(name = "delete")]
    Delete,
    #[component(name = "trade")]
    Trade(Trade),
    #[component(name = "transfer")]
    Transfer(Transfer),
}

#[doc = r" `connector.item`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct Item {
    #[component(name = "provider-id")]
    pub(crate) provider_id: String,
    pub(crate) record: Vec<u8>,
    pub(crate) outcome: Outcome,
}

#[doc = r" `connector.license`: a signed license and the current time."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct License {
    pub(crate) message: Vec<u8>,
    pub(crate) signature: Vec<u8>,
    pub(crate) now: i64,
}

#[doc = r" Lowers `license` with `now`, the current time in Unix seconds."]
pub(crate) fn license(license: &crate::license::License, now: i64) -> License {
    License {
        message: license.message().to_vec(),
        signature: license.signature().to_vec(),
        now,
    }
}

#[doc = r" `connector.option-value`."]
#[derive(ComponentType, Lower)]
#[component(variant)]
pub(crate) enum OptionValue {
    #[component(name = "text")]
    Text(String),
    #[component(name = "text-list")]
    TextList(Vec<String>),
    #[component(name = "flag")]
    Flag(bool),
    #[component(name = "integer")]
    Integer(i64),
    #[component(name = "decimal")]
    Decimal(String),
    #[component(name = "date")]
    Date(String),
}

#[doc = r" `connector.plugin-option`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct PluginOption {
    pub(crate) name: String,
    pub(crate) value: OptionValue,
}

#[doc = r" Lowers host options into `connector.plugin-option` values."]
pub(crate) fn lower_options(options: &[HostPluginOption]) -> Vec<PluginOption> {
    options
        .iter()
        .map(|option| PluginOption {
            name: option.name.clone(),
            value: match &option.value {
                HostOptionValue::Text(text) => OptionValue::Text(text.clone()),
                HostOptionValue::TextList(items) => OptionValue::TextList(items.clone()),
                HostOptionValue::Flag(flag) => OptionValue::Flag(*flag),
                HostOptionValue::Integer(number) => OptionValue::Integer(*number),
                HostOptionValue::Decimal(text) => OptionValue::Decimal(text.clone()),
                HostOptionValue::Date(text) => OptionValue::Date(text.clone()),
            },
        })
        .collect()
}

#[doc = r" `connector.page-input`: everything a plugin call receives, and nothing more."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct PageInput {
    pub(crate) credential: Vec<u8>,
    pub(crate) cursor: Option<Vec<u8>>,
    #[component(name = "session-state")]
    pub(crate) session_state: Option<Vec<u8>>,
    pub(crate) mode: Mode,
    #[component(name = "now-millis")]
    pub(crate) now_millis: i64,
    pub(crate) endpoint: Option<String>,
    pub(crate) options: Vec<PluginOption>,
    pub(crate) license: Option<License>,
}

#[doc = r" `connector.plugin-error`."]
#[derive(ComponentType, Lift)]
#[component(variant)]
pub(crate) enum PluginError {
    #[component(name = "license-invalid")]
    LicenseInvalid(String),
    #[component(name = "rate-limited")]
    RateLimited(Option<u32>),
    #[component(name = "transient")]
    Transient(String),
    #[component(name = "rejected")]
    Rejected(String),
    #[component(name = "failed")]
    Failed(String),
}

#[doc = r" `connector.page-output`."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct PageOutput {
    pub(crate) accounts: Vec<ManagedAccount>,
    pub(crate) items: Vec<Item>,
    pub(crate) cursor: Vec<u8>,
    pub(crate) done: bool,
    #[component(name = "full-resync-required")]
    pub(crate) full_resync_required: bool,
    #[component(name = "session-state")]
    pub(crate) session_state: Option<Vec<u8>>,
    #[component(name = "updated-credential")]
    pub(crate) updated_credential: Option<Vec<u8>>,
}

#[doc = r" `connector.sync-error`."]
#[derive(ComponentType, Lift)]
#[component(variant)]
pub(crate) enum SyncError {
    #[component(name = "reauthorization-required")]
    ReauthorizationRequired(String),
    #[component(name = "license-invalid")]
    LicenseInvalid(String),
    #[component(name = "rate-limited")]
    RateLimited(Option<u32>),
    #[component(name = "transient")]
    Transient(String),
    #[component(name = "failed")]
    Failed(String),
}

#[doc = r" `connector.authorization-start`: the page the user opens and the opaque state to poll with."]
#[derive(ComponentType, Lift)]
#[component(record)]
pub(crate) struct AuthorizationStart {
    pub(crate) url: String,
    #[component(name = "poll-state")]
    pub(crate) poll_state: Vec<u8>,
}

#[doc = r" `connector.authorization-status`."]
#[derive(ComponentType, Lift)]
#[component(variant)]
pub(crate) enum AuthorizationStatus {
    #[component(name = "pending")]
    Pending,
    #[component(name = "authorized")]
    Authorized(Vec<u8>),
    #[component(name = "denied")]
    Denied(String),
}
