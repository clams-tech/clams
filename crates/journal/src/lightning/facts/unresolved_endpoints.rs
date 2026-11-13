#![doc = "Settlement endpoints whose counterpart wallet is not resolved."]
use super::{
    ConnectionId, InvoiceId, Network, PaymentId, SettlementCorrelation, UnresolvedEndpointId,
};

#[doc = r" The source direction and stable identity of a retained but incomplete endpoint."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnresolvedEndpointIdentity {
    #[doc = r" An outgoing payment whose complete settlement facts are unavailable."]
    Payment {
        #[doc = r" The source wallet that reported the payment."]
        wallet: ConnectionId,
        #[doc = r" The source-native payment identifier."]
        id: PaymentId,
    },
    #[doc = r" An incoming invoice settlement whose complete facts are unavailable."]
    Invoice {
        #[doc = r" The source wallet that reported the invoice."]
        wallet: ConnectionId,
        #[doc = r" The source-native invoice settlement identifier."]
        id: InvoiceId,
    },
    #[doc = r" A retained endpoint whose direction is not known."]
    Unknown {
        #[doc = r" The source wallet that retained the endpoint."]
        wallet: ConnectionId,
        #[doc = r" Its validated source-stable opaque identifier."]
        id: UnresolvedEndpointId,
    },
}

#[doc = r" Correlation and source identity retained for an incomplete Lightning endpoint."]
#[doc = ""]
#[doc = r" This carries no amount, settlement link, or authority to create an activity."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedSettlementEndpoint {
    network: Network,
    correlation: SettlementCorrelation,
    identity: UnresolvedEndpointIdentity,
}

impl UnresolvedSettlementEndpoint {
    #[doc = r" Retains the typed identity and correlation of one incomplete endpoint."]
    #[must_use]
    pub const fn new(
        network: Network,
        correlation: SettlementCorrelation,
        identity: UnresolvedEndpointIdentity,
    ) -> Self {
        Self {
            network,
            correlation,
            identity,
        }
    }

    #[doc = r" Returns the Bitcoin network associated with this endpoint."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns protocol correlation evidence retained for the endpoint."]
    #[must_use]
    pub const fn correlation(&self) -> &SettlementCorrelation {
        &self.correlation
    }

    #[doc = r" Returns the source direction and stable source identity."]
    #[must_use]
    pub const fn identity(&self) -> &UnresolvedEndpointIdentity {
        &self.identity
    }
}
