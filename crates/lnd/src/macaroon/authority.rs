#![doc = r" Decoding of macaroon identifiers into permissions and the read-only authority check."]
use prost::Message;

use super::{
    LndAuthorityError, LndDisallowedPermission, LndMacaroonError, LndMissingPermissions,
    MacaroonFailure, methods::LndReadMethod,
};

pub(super) const BAKERY_IDENTIFIER_VERSION: u8 = 3;
const URI_ENTITY: &str = "uri";
const READ_ACTION: &str = "read";
const READ_ENTITIES: [&str; 31] = [
    "onchain",
    "offchain",
    "address",
    "message",
    "peers",
    "info",
    "invoices",
    "signer",
    "macaroon",
    "lit-status",
    "lit-sessions",
    "lit-accounts",
    "lit-autopilot",
    "lit-firewall",
    "lit-proxy",
    "loop",
    "pool",
    "faraday",
    "taproot-assets",
    "assets",
    "universe",
    "proofs",
    "mint",
    "rfq",
    "price-oracle",
    "channels",
    "chain",
    "wallet",
    "autopilot",
    "neutrino",
    "watchtower",
];
const EXTRA_READ_ONLY_URIS: [&str; 16] = [
    "/litrpc.Proxy/GetInfo",
    "/litrpc.Status/SubServerStatus",
    "/litrpc.Sessions/ListSessions",
    "/lnrpc.State/GetState",
    "/lnrpc.State/SubscribeState",
    "/lnrpc.Lightning/WalletBalance",
    "/lnrpc.Lightning/ChannelBalance",
    "/lnrpc.Lightning/PendingChannels",
    "/lnrpc.Lightning/LookupInvoice",
    "/lnrpc.Lightning/ListPeers",
    "/lnrpc.Lightning/FeeReport",
    "/verrpc.Versioner/GetVersion",
    "/routerrpc.Router/TrackPaymentV2",
    "/invoicesrpc.Invoices/LookupInvoiceV2",
    "/walletrpc.WalletKit/ListUnspent",
    "/walletrpc.WalletKit/ListSweeps",
];

#[derive(Clone, PartialEq, Message)]
pub(super) struct MacaroonId {
    #[prost(bytes = "vec", tag = "1")]
    pub(super) nonce: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub(super) storage_id: Vec<u8>,
    #[prost(message, repeated, tag = "3")]
    pub(super) ops: Vec<Operation>,
}

#[derive(Clone, PartialEq, Message)]
pub(super) struct Operation {
    #[prost(string, tag = "1")]
    pub(super) entity: String,
    #[prost(string, repeated, tag = "2")]
    pub(super) actions: Vec<String>,
}

#[doc = r" One declared `entity:action` permission."]
struct Permission {
    entity: String,
    action: String,
}

impl Permission {
    #[doc = r" Whether the permission is a stock LND entity read or a `uri` permission for"]
    #[doc = r" one of the closed read methods Clams calls. Other entities and `uri` methods"]
    #[doc = r" are uncertain and are treated as able to write."]
    fn is_read_only(&self) -> bool {
        if self.entity == URI_ENTITY {
            LndReadMethod::all()
                .iter()
                .any(|method| method.uri() == self.action)
                || EXTRA_READ_ONLY_URIS.contains(&self.action.as_str())
        } else {
            self.action == READ_ACTION && READ_ENTITIES.contains(&self.entity.as_str())
        }
    }

    fn is(&self, entity: &str, action: &str) -> bool {
        self.entity == entity && self.action == action
    }
}

#[doc = r" Accept a macaroon whose declared permissions are all read-only and cover every"]
#[doc = r" required method, either by its exact `uri` permission or by the broad"]
#[doc = r" `entity:action` permission LND checks first."]
pub(super) fn require_read_only_authority(identifier: &[u8]) -> Result<(), LndMacaroonError> {
    let id = decode_canonical_bakery_identifier(identifier)?;
    let granted = declared_permissions(id.ops)?;
    if let Some(bad) = granted.iter().find(|perm| !perm.is_read_only()) {
        return Err(LndAuthorityError::NotReadOnly {
            disallowed: LndDisallowedPermission::from_pair(&bad.entity, &bad.action),
        }
        .into());
    }
    let uncovered = LndReadMethod::all()
        .iter()
        .copied()
        .filter(|method| !covers(&granted, *method));
    match LndMissingPermissions::from_methods(uncovered) {
        Some(missing) => Err(LndAuthorityError::MissingPermissions { missing }.into()),
        None => Ok(()),
    }
}

fn covers(granted: &[Permission], method: LndReadMethod) -> bool {
    let (entity, action) = method.permission();
    granted
        .iter()
        .any(|permission| permission.is(URI_ENTITY, method.uri()) || permission.is(entity, action))
}

fn decode_canonical_bakery_identifier(identifier: &[u8]) -> Result<MacaroonId, LndMacaroonError> {
    let Some((&version, encoded)) = identifier.split_first() else {
        return Err(LndMacaroonError::InvalidIdentifier);
    };
    if version != BAKERY_IDENTIFIER_VERSION {
        return Err(LndMacaroonError::InvalidIdentifier);
    }
    let id = MacaroonId::decode(encoded).map_err(MacaroonFailure::Identifier)?;
    if id.encode_to_vec() != encoded {
        return Err(LndMacaroonError::InvalidIdentifier);
    }

    Ok(id)
}

fn declared_permissions(declared: Vec<Operation>) -> Result<Vec<Permission>, LndMacaroonError> {
    let mut permissions = Vec::new();
    for operation in declared {
        if operation.entity.is_empty() || operation.actions.is_empty() {
            return Err(LndMacaroonError::InvalidIdentifier);
        }
        for action in operation.actions {
            if action.is_empty() {
                return Err(LndMacaroonError::InvalidIdentifier);
            }
            permissions.push(Permission {
                entity: operation.entity.clone(),
                action,
            });
        }
    }
    Ok(permissions)
}
