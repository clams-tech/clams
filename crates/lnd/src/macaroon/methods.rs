#![doc = r" The read-only LND methods Clams calls to account for a node's full balance."]
use std::fmt;

#[doc = r" The `lncli` command that bakes the least-privilege macaroon Clams needs."]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LndBakeMacaroonCommand;

impl fmt::Display for LndBakeMacaroonCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("lncli bakemacaroon --save_to clams-lnd.macaroon")?;
        for method in LndReadMethod::all() {
            write!(formatter, " uri:{}", method.uri())?;
        }
        Ok(())
    }
}

#[doc = r" One closed LND RPC that a Clams sync calls."]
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

const REQUIRED_METHODS: [LndReadMethod; 7] = [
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

    #[doc = r" Every method a Clams sync calls; a macaroon must authorize all of them."]
    pub(crate) const fn all() -> &'static [Self] {
        &REQUIRED_METHODS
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
