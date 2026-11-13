#![doc = r" Read-only LND method sets required by each Clams sync profile."]
#[doc = r" The LND sync profile whose read methods a macaroon must authorize."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LndReadProfile {
    #[doc = r" Invoice, payment, and forwarding settlement history only."]
    SettlementHistory,
    #[doc = r" Settlement history plus wallet transactions and channel snapshots."]
    SettlementAndNative,
}

impl LndReadProfile {
    #[doc = r" The profile's stable configuration name."]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SettlementHistory => "settlement_history",
            Self::SettlementAndNative => "settlement_and_native",
        }
    }

    pub(crate) const fn methods(self) -> &'static [LndReadMethod] {
        match self {
            Self::SettlementHistory => &SETTLEMENT_METHODS,
            Self::SettlementAndNative => &NATIVE_METHODS,
        }
    }

    pub(crate) const fn includes_native(self) -> bool {
        matches!(self, Self::SettlementAndNative)
    }
}

#[doc = r" One closed LND RPC that a sync profile calls."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LndReadMethod {
    GetInfo,
    ListInvoices,
    ListPayments,
    ForwardingHistory,
    GetTransactions,
    ListChannels,
    ClosedChannels,
}

const SETTLEMENT_METHODS: [LndReadMethod; 4] = [
    LndReadMethod::GetInfo,
    LndReadMethod::ListInvoices,
    LndReadMethod::ListPayments,
    LndReadMethod::ForwardingHistory,
];
const NATIVE_METHODS: [LndReadMethod; 7] = [
    LndReadMethod::GetInfo,
    LndReadMethod::ListInvoices,
    LndReadMethod::ListPayments,
    LndReadMethod::ForwardingHistory,
    LndReadMethod::GetTransactions,
    LndReadMethod::ListChannels,
    LndReadMethod::ClosedChannels,
];

impl LndReadMethod {
    #[doc = r" The full gRPC method path that LND accepts as a `uri` permission action."]
    pub(crate) const fn uri(self) -> &'static str {
        match self {
            Self::GetInfo => "/lnrpc.Lightning/GetInfo",
            Self::ListInvoices => "/lnrpc.Lightning/ListInvoices",
            Self::ListPayments => "/lnrpc.Lightning/ListPayments",
            Self::ForwardingHistory => "/lnrpc.Lightning/ForwardingHistory",
            Self::GetTransactions => "/lnrpc.Lightning/GetTransactions",
            Self::ListChannels => "/lnrpc.Lightning/ListChannels",
            Self::ClosedChannels => "/lnrpc.Lightning/ClosedChannels",
        }
    }

    #[doc = r" The broad `entity:action` permission LND also accepts for this method, from"]
    #[doc = r" `MainRPCServerPermissions` in the pinned LND `rpcserver.go`."]
    pub(crate) const fn permission(self) -> (&'static str, &'static str) {
        match self {
            Self::GetInfo => ("info", "read"),
            Self::ListInvoices => ("invoices", "read"),
            Self::ListPayments
            | Self::ForwardingHistory
            | Self::ListChannels
            | Self::ClosedChannels => ("offchain", "read"),
            Self::GetTransactions => ("onchain", "read"),
        }
    }

    #[doc = r" Every method any profile calls, in profile order."]
    pub(crate) const fn all() -> &'static [Self] {
        &NATIVE_METHODS
    }

    pub(crate) const fn bit(self) -> u8 {
        match self {
            Self::GetInfo => 1,
            Self::ListInvoices => 1 << 1,
            Self::ListPayments => 1 << 2,
            Self::ForwardingHistory => 1 << 3,
            Self::GetTransactions => 1 << 4,
            Self::ListChannels => 1 << 5,
            Self::ClosedChannels => 1 << 6,
        }
    }
}
