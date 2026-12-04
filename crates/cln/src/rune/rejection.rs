#![doc = r" Rejection of CLN runes that can write or lack required methods."]
use std::fmt;

use super::methods::{CLN_REQUIRED_METHODS, ClnCreateRuneCommand};

const CREATE_RUNE: CreateRuneAdvice = CreateRuneAdvice;
const WRITE_RISK: &str = "Clams only reads, and a credential that can write lets a compromised machine spend from the node";

#[doc = r" Why a well-formed rune cannot serve a Clams sync."]
#[doc = r""]
#[doc = r" Messages name only Core Lightning methods, never rune content."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClnAuthorityError {
    #[doc = r" No restriction bounds the methods, so the rune can call any method."]
    #[error(
        "Core Lightning rune does not restrict which methods it can call, so it can call any method, including pay and withdraw; {WRITE_RISK}; {}",
        CREATE_RUNE
    )]
    Unrestricted,
    #[doc = r" The method restrictions are not provably limited to read-only methods."]
    #[error(
        "Core Lightning rune is not read-only: its method restrictions allow a method outside list*, get* and summary (excluding listdatastore), or Clams cannot prove that they do not; {WRITE_RISK}; {}",
        CREATE_RUNE
    )]
    NotReadOnly,
    #[doc = r" The rune is read-only but its restrictions can block a required method."]
    #[error(
        "Core Lightning rune does not allow methods Clams needs to account for the node's full balance: {missing}; {}",
        CREATE_RUNE
    )]
    MissingMethods {
        #[doc = r" The required methods the rune can block."]
        missing: ClnMissingMethods,
    },
}

#[doc = r" The nonempty set of required methods a rune's restrictions can block."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClnMissingMethods([bool; CLN_REQUIRED_METHODS.len()]);

impl ClnMissingMethods {
    pub(super) fn from_methods<'method>(
        methods: impl IntoIterator<Item = &'method str>,
    ) -> Option<Self> {
        let mut missing = [false; CLN_REQUIRED_METHODS.len()];
        for method in methods {
            let position = CLN_REQUIRED_METHODS
                .iter()
                .position(|known| *known == method)?;
            *missing.get_mut(position)? = true;
        }
        missing.contains(&true).then_some(Self(missing))
    }
}

impl fmt::Display for ClnMissingMethods {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = CLN_REQUIRED_METHODS
            .iter()
            .zip(self.0)
            .filter_map(|(method, missing)| missing.then_some(*method));
        for (index, method) in names.enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            formatter.write_str(method)?;
        }
        Ok(())
    }
}

#[doc = r" Recovery advice naming the command that creates a suitable rune."]
struct CreateRuneAdvice;

impl fmt::Display for CreateRuneAdvice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "create a read-only rune with: {ClnCreateRuneCommand}"
        )
    }
}
