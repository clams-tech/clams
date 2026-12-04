#![doc = "The saved CA role each configured connection's transport reads."]

use super::super::super::material::RuntimeMaterialRole;
use crate::connections::ConnectionDescriptor;
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, LndTransport};

pub(in super::super) fn ca_role(descriptor: &ConnectionDescriptor) -> Option<RuntimeMaterialRole> {
    let settings = descriptor
        .configuration
        .as_ref()?
        .configuration
        .settings
        .as_ref()?;
    match settings {
        ConnectionSettings::CoreLn(_) => Some(RuntimeMaterialRole::CoreLnCa),
        ConnectionSettings::Lnd(settings) => Some(if settings.transport == LndTransport::Lnc {
            RuntimeMaterialRole::LncCa
        } else {
            RuntimeMaterialRole::LndCa
        }),
        ConnectionSettings::Nwc(_) => Some(RuntimeMaterialRole::NwcAdditionalRoot),
        ConnectionSettings::Phoenixd(_) => Some(RuntimeMaterialRole::PhoenixdCa),
        ConnectionSettings::BitcoinAddress(_)
        | ConnectionSettings::BitcoinXpub(_)
        | ConnectionSettings::BitcoinDescriptor(_)
        | ConnectionSettings::LiquidDescriptor(_)
        | ConnectionSettings::Plugin(_)
        | ConnectionSettings::Custom(_)
        | _ => None,
    }
}
