#![doc = r" Rejection of CLN runes that can write or lack required methods."]
use std::fmt;

use super::profile::{ALL_METHODS, ClnReadProfile};

const WRITE_RISK: &str = "Clams only reads, and a credential that can write lets a compromised machine spend from the node";

#[doc = r" Why a well-formed rune cannot serve one sync profile."]
#[doc = r""]
#[doc = r" Messages name only Core Lightning methods and the profile, never rune content."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClnAuthorityError {
    #[doc = r" No restriction bounds the methods, so the rune can call any method."]
    #[error(
        "Core Lightning rune does not restrict which methods it can call, so it can call any method, including pay and withdraw; {WRITE_RISK}; {}",
        CreateRuneCommand(*profile)
    )]
    Unrestricted {
        #[doc = r" The selected sync profile."]
        profile: ClnReadProfile,
    },
    #[doc = r" The method restrictions are not provably limited to read-only methods."]
    #[error(
        "Core Lightning rune is not read-only: its method restrictions allow a method outside list*, get* and summary (excluding listdatastore), or Clams cannot prove that they do not; {WRITE_RISK}; {}",
        CreateRuneCommand(*profile)
    )]
    NotReadOnly {
        #[doc = r" The selected sync profile."]
        profile: ClnReadProfile,
    },
    #[doc = r" The rune is read-only but its restrictions can block a profile method."]
    #[error(
        "Core Lightning rune does not allow methods that the {} profile needs: {missing}; {}",
        profile.name(),
        CreateRuneCommand(*profile)
    )]
    MissingMethods {
        #[doc = r" The selected sync profile."]
        profile: ClnReadProfile,
        #[doc = r" The profile methods the rune can block."]
        missing: ClnMissingMethods,
    },
}

#[doc = r" The nonempty set of profile methods a rune's restrictions can block."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClnMissingMethods([bool; ALL_METHODS.len()]);

impl ClnMissingMethods {
    pub(super) fn from_methods<'method>(
        methods: impl IntoIterator<Item = &'method str>,
    ) -> Option<Self> {
        let mut missing = [false; ALL_METHODS.len()];
        for method in methods {
            let position = ALL_METHODS.iter().position(|known| *known == method)?;
            *missing.get_mut(position)? = true;
        }
        missing.contains(&true).then_some(Self(missing))
    }
}

impl fmt::Display for ClnMissingMethods {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = ALL_METHODS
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

#[doc = r" The `lightning-cli` command that creates the least-privilege rune for a profile."]
struct CreateRuneCommand(ClnReadProfile);

impl fmt::Display for CreateRuneCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "create a read-only rune for the {} profile with: lightning-cli createrune restrictions='[[",
            self.0.name()
        )?;
        for (index, method) in self.0.methods().iter().enumerate() {
            if index > 0 {
                formatter.write_str(",")?;
            }
            write!(formatter, "\"method={method}\"")?;
        }
        formatter.write_str("]]'")
    }
}
