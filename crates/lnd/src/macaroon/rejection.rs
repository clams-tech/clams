#![doc = r" Rejection of LND macaroons that can write or lack required permissions."]
use std::fmt;

use super::profile::{LndReadMethod, LndReadProfile};

#[doc = r" Why a well-formed macaroon cannot serve one sync profile."]
#[doc = r""]
#[doc = r" Messages name only LND permissions and the profile, never credential bytes."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LndAuthorityError {
    #[doc = r" The macaroon is read-only but cannot call every method the profile needs."]
    #[error(
        "LND macaroon is missing read permissions that the {} profile needs: {missing}; {}",
        profile.name(),
        BakeCommand(*profile)
    )]
    MissingPermissions {
        #[doc = r" The selected sync profile."]
        profile: LndReadProfile,
        #[doc = r" The profile methods the macaroon cannot call."]
        missing: LndMissingPermissions,
    },
    #[doc = r" The macaroon grants a permission that is not provably read-only."]
    #[error(
        "LND macaroon is not read-only: it grants a write, generate or other permission that Clams cannot verify as read-only; Clams only reads, and a credential that can write lets a compromised machine spend from the node; {}",
        BakeCommand(*profile)
    )]
    NotReadOnly {
        #[doc = r" The selected sync profile."]
        profile: LndReadProfile,
    },
}

#[doc = r" The nonempty set of profile methods a macaroon cannot call."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LndMissingPermissions(u8);

impl LndMissingPermissions {
    pub(super) fn from_methods(methods: impl IntoIterator<Item = LndReadMethod>) -> Option<Self> {
        let bits = methods
            .into_iter()
            .fold(0, |bits, method| bits | method.bit());
        (bits != 0).then_some(Self(bits))
    }

    fn methods(self) -> impl Iterator<Item = LndReadMethod> {
        LndReadMethod::all()
            .iter()
            .copied()
            .filter(move |method| self.0 & method.bit() != 0)
    }
}

impl fmt::Display for LndMissingPermissions {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, method) in self.methods().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            let (entity, action) = method.permission();
            write!(formatter, "uri:{} (or {entity}:{action})", method.uri())?;
        }
        Ok(())
    }
}

#[doc = r" The `lncli` command that bakes the least-privilege macaroon for a profile."]
struct BakeCommand(LndReadProfile);

impl fmt::Display for BakeCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "bake a read-only macaroon for the {} profile with: lncli bakemacaroon --save_to clams-lnd.macaroon",
            self.0.name()
        )?;
        for method in self.0.methods() {
            write!(formatter, " uri:{}", method.uri())?;
        }
        Ok(())
    }
}
