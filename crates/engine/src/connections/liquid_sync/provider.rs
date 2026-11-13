#![doc = "Provider session abstraction and per-script history for Liquid sync."]

use std::collections::BTreeMap;

use bitcoin::Txid;
use clams_storage_sqlite::LiquidHeader;

use super::{
    error::LiquidSyncError,
    esplora_rpc::EsploraRpc,
    fold::{LiquidScript, merge_confirmed},
    rpc::Rpc,
};

#[doc = "What a provider reported for one script: confirmed history, its change key and block coordinates."]
pub(super) struct ScriptHistory {
    pub(super) confirmed: Vec<(Txid, u32)>,
    pub(super) status: Option<Vec<u8>>,
    pub(super) coords: Vec<LiquidHeader>,
}

#[doc = "The provider session a sync runs on."]
pub(super) enum Provider<'a> {
    Electrum(Rpc<'a>),
    Esplora(EsploraRpc<'a>),
}

fn scripts_bytes<'s>(scripts: &[&'s LiquidScript]) -> Vec<&'s [u8]> {
    scripts
        .iter()
        .map(|script| script.script.as_slice())
        .collect()
}

impl Provider<'_> {
    pub(super) fn tip(&self) -> Result<LiquidHeader, LiquidSyncError> {
        match self {
            Self::Electrum(rpc) => rpc.tip(),
            Self::Esplora(rpc) => rpc.tip(),
        }
    }

    #[doc = "The provider's block coordinates at `height`, used to compare with the stored tip."]
    pub(super) fn header_at(&self, height: u32) -> Result<LiquidHeader, LiquidSyncError> {
        match self {
            Self::Electrum(rpc) => rpc
                .headers(&[height])?
                .into_iter()
                .next()
                .ok_or(LiquidSyncError::Rejected),
            Self::Esplora(rpc) => rpc.header_at(height),
        }
    }

    pub(super) fn histories(
        &self,
        scripts: &[&LiquidScript],
    ) -> Result<Vec<ScriptHistory>, LiquidSyncError> {
        match self {
            Self::Electrum(rpc) => {
                let hashes: Vec<_> = scripts.iter().map(|script| script.script_hash()).collect();
                rpc.histories(&hashes)?
                    .into_iter()
                    .map(|entries| {
                        let mut confirmed = BTreeMap::new();
                        merge_confirmed(&mut confirmed, &entries)?;
                        Ok(ScriptHistory {
                            confirmed: confirmed.into_iter().collect(),
                            status: super::rpc::status_bytes(&entries)?,
                            coords: Vec::new(),
                        })
                    })
                    .collect()
            }
            Self::Esplora(rpc) => rpc.histories(&scripts_bytes(scripts)),
        }
    }

    pub(super) fn statuses(
        &self,
        scripts: &[&LiquidScript],
    ) -> Result<Vec<Option<Vec<u8>>>, LiquidSyncError> {
        match self {
            Self::Electrum(rpc) => {
                let hashes: Vec<_> = scripts.iter().map(|script| script.script_hash()).collect();
                rpc.statuses(&hashes)
            }
            Self::Esplora(rpc) => rpc.counts(&scripts_bytes(scripts)),
        }
    }

    #[doc = "Whether a stored change key differs from the current one; Esplora keys compare by count."]
    pub(super) fn changed(&self, stored: Option<&[u8]>, current: Option<&[u8]>) -> bool {
        match self {
            Self::Electrum(_) => stored != current,
            Self::Esplora(_) => {
                stored.map(|key| key.get(..8).unwrap_or(key))
                    != current.map(|key| key.get(..8).unwrap_or(key))
            }
        }
    }

    pub(super) fn transactions(
        &self,
        txids: &[Txid],
    ) -> Result<Vec<(Txid, Vec<u8>)>, LiquidSyncError> {
        match self {
            Self::Electrum(rpc) => rpc.transactions(txids),
            Self::Esplora(rpc) => rpc.transactions(txids),
        }
    }

    #[doc = "Block coordinates for `heights`: fetched by Electrum, taken from the history rows by Esplora."]
    #[doc = ""]
    #[doc = "Returns the headers and how many were requested from the provider."]
    pub(super) fn headers(
        &self,
        heights: &[u32],
        coords: &BTreeMap<u32, LiquidHeader>,
        tip: &LiquidHeader,
    ) -> Result<(Vec<LiquidHeader>, usize), LiquidSyncError> {
        match self {
            Self::Electrum(rpc) => {
                let (from_tip, to_fetch): (Vec<u32>, Vec<u32>) =
                    heights.iter().partition(|height| **height == tip.height);
                let mut headers = rpc.headers(&to_fetch)?;
                if !from_tip.is_empty() {
                    headers.push(tip.clone());
                }
                Ok((headers, to_fetch.len()))
            }
            Self::Esplora(_) => heights
                .iter()
                .map(|height| coords.get(height).cloned().ok_or(LiquidSyncError::Rejected))
                .collect::<Result<Vec<_>, _>>()
                .map(|headers| (headers, 0)),
        }
    }
}
