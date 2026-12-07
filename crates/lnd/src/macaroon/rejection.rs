#![doc = r" Rejection of LND macaroons that can write or lack required permissions."]
use std::fmt::{self, Write as _};

use super::methods::{LndBakeMacaroonCommand, LndReadMethod};

#[doc = r" Compact copyable summary of the first disallowed `entity:action` permission."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LndDisallowedPermission {
    buf: [u8; 96],
    len: u8,
}

impl LndDisallowedPermission {
    pub(super) fn from_pair(entity: &str, action: &str) -> Self {
        let mut buf = [0_u8; 96];
        let mut pos = 0_usize;
        for part in [entity, ":", action] {
            for &byte in part.as_bytes() {
                let Some(slot) = buf.get_mut(pos) else {
                    break;
                };
                *slot = if byte.is_ascii_graphic() { byte } else { b'?' };
                pos = pos.saturating_add(1);
            }
        }
        Self {
            buf,
            len: u8::try_from(pos).unwrap_or(96),
        }
    }
}

impl fmt::Display for LndDisallowedPermission {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let end = usize::from(self.len).min(self.buf.len());
        if let Some(bytes) = self.buf.get(..end) {
            for &byte in bytes {
                formatter.write_char(char::from(byte))?;
            }
        }
        Ok(())
    }
}

#[doc = r" Why a well-formed macaroon cannot serve a Clams sync."]
#[doc = r""]
#[doc = r" Messages name only LND permissions, never credential bytes."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LndAuthorityError {
    #[doc = r" The macaroon is read-only but cannot call every required method."]
    #[error(
        "LND macaroon is missing read permissions Clams needs to account for the node's full balance: {missing}; {BAKE}"
    )]
    MissingPermissions {
        #[doc = r" The required methods the macaroon cannot call."]
        missing: LndMissingPermissions,
    },
    #[doc = r" The macaroon grants a permission that is not provably read-only."]
    #[error(
        "LND macaroon is not read-only (disallowed permission `{disallowed}`): it grants a write, generate or other permission that Clams cannot verify as read-only; Clams only reads, and a credential that can write lets a compromised machine spend from the node; {BAKE}"
    )]
    NotReadOnly {
        #[doc = r" The first disallowed `entity:action` permission found in the macaroon."]
        disallowed: LndDisallowedPermission,
    },
}

#[doc = r" The nonempty set of required methods a macaroon cannot call."]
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

#[doc = r" Recovery advice naming the command that bakes a suitable macaroon."]
struct BakeAdvice;

const BAKE: BakeAdvice = BakeAdvice;

impl fmt::Display for BakeAdvice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "bake a read-only macaroon with: {LndBakeMacaroonCommand}"
        )
    }
}
