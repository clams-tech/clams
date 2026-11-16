#![doc = r" Exact output legs shared by node-wallet close and claim-spend journals."]
use super::NodeWalletClaim;
use crate::{AccountRole, ActivityKind, PostingIntent};
use bitcoin::OutPoint;
use clams_ledger::{Amount, AssetId, ConnectionId, EntrySide, Instrument, LineId};
use std::collections::BTreeSet;

#[doc = r" One owner's postings for one node-wallet transaction."]
pub(super) struct Legs {
    pub owner: ConnectionId,
    pub asset: AssetId,
    pub activity: ActivityKind,
    pub prefix: &'static str,
    pub postings: Vec<PostingIntent>,
    #[doc = r" The owner's onchain wallet."]
    pub wallet: Instrument,
    #[doc = r" The channel instrument the journal's channel-wide lines land on."]
    pub channel: Instrument,
    seen: BTreeSet<OutPoint>,
}

impl Legs {
    pub(super) const fn new(
        owner: ConnectionId,
        asset: AssetId,
        activity: ActivityKind,
        prefix: &'static str,
        channel: Instrument,
    ) -> Self {
        Self {
            owner,
            asset,
            activity,
            prefix,
            postings: Vec::new(),
            wallet: Instrument::wallet(owner),
            channel,
            seen: BTreeSet::new(),
        }
    }

    pub(super) fn line(&self, name: &str) -> Result<LineId, String> {
        LineId::new(&format!("{}:{}:{name}", self.prefix, self.owner)).map_err(|e| e.to_string())
    }

    pub(super) fn push(
        &mut self,
        instrument: Instrument,
        name: &str,
        side: EntrySide,
        msats: u64,
        role: AccountRole,
    ) -> Result<(), String> {
        self.push_as(self.activity, instrument, name, side, msats, role)
    }

    #[doc = r" Posts one leg under an activity other than the journal's own."]
    pub(super) fn push_as(
        &mut self,
        activity: ActivityKind,
        instrument: Instrument,
        name: &str,
        side: EntrySide,
        msats: u64,
        role: AccountRole,
    ) -> Result<(), String> {
        let line = self.line(name)?;
        self.postings.push(PostingIntent::new(
            line,
            instrument,
            self.asset,
            side,
            Amount::from_msats(msats),
            role,
            activity,
        ));
        Ok(())
    }

    #[doc = r" Posts each distinct, positive output once and returns their exact total."]
    pub(super) fn outputs(
        &mut self,
        instrument: Instrument,
        kind: &str,
        outputs: &[(OutPoint, u64)],
        side: EntrySide,
        role: AccountRole,
    ) -> Result<u64, String> {
        self.outputs_as(self.activity, instrument, kind, outputs, side, role)
    }

    #[doc = r" Posts outputs like [`Self::outputs`] under another activity."]
    pub(super) fn outputs_as(
        &mut self,
        activity: ActivityKind,
        instrument: Instrument,
        kind: &str,
        outputs: &[(OutPoint, u64)],
        side: EntrySide,
        role: AccountRole,
    ) -> Result<u64, String> {
        self.post_outputs(
            activity,
            kind,
            outputs
                .iter()
                .map(|(outpoint, sats)| (*outpoint, *sats, instrument)),
            side,
            role,
        )
    }

    #[doc = r" Posts each claim like [`Self::outputs`] on the channel it came from, or on"]
    #[doc = r" the owner's unattributed instrument when the node does not name that channel."]
    pub(super) fn claims(
        &mut self,
        kind: &str,
        claims: &[NodeWalletClaim],
        side: EntrySide,
    ) -> Result<u64, String> {
        let owner = self.owner;
        self.post_outputs(
            self.activity,
            kind,
            claims.iter().map(|claim| {
                (
                    claim.outpoint,
                    claim.sats,
                    crate::instruments::channel_or_unattributed(owner, claim.funding),
                )
            }),
            side,
            AccountRole::ChannelClaim,
        )
    }

    fn post_outputs(
        &mut self,
        activity: ActivityKind,
        kind: &str,
        outputs: impl IntoIterator<Item = (OutPoint, u64, Instrument)>,
        side: EntrySide,
        role: AccountRole,
    ) -> Result<u64, String> {
        let mut total = 0_u64;
        for (outpoint, sats, instrument) in outputs {
            if !self.seen.insert(outpoint) || sats == 0 {
                return Err("node-wallet output is invalid".into());
            }
            let msats = sats
                .checked_mul(1000)
                .ok_or("node-wallet amount overflow")?;
            total = total
                .checked_add(msats)
                .ok_or("node-wallet amount overflow")?;
            self.push_as(
                activity,
                instrument,
                &format!("{kind}:{outpoint}"),
                side,
                msats,
                role,
            )?;
        }
        Ok(total)
    }
}
