#![doc = "Per-source activity kind enums and the facts each kind carries."]
use super::ActivityKind;

#[doc = r" On-chain Bitcoin wallet activity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BitcoinActivityKind {
    #[doc = r" Value received from outside the supplied ownership scope."]
    Receive,
    #[doc = r" Value paid outside the supplied ownership scope."]
    Send,
    #[doc = r" Value transferred between owned Bitcoin wallets."]
    Transfer,
    #[doc = r" Value rearranged within one Bitcoin wallet."]
    Consolidation,
    #[doc = r" A confirmed coinbase receipt."]
    Mining,
}

impl BitcoinActivityKind {
    pub(super) const fn facts(self) -> (&'static str, bool) {
        match self {
            Self::Receive => ("receive", true),
            Self::Send => ("send", true),
            Self::Transfer => ("transfer", false),
            Self::Consolidation => ("consolidation", false),
            Self::Mining => ("bitcoin.mining", true),
        }
    }
}

#[doc = r" Off-chain Lightning payment activity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LightningActivityKind {
    #[doc = r" A settled incoming Lightning event."]
    Receive,
    #[doc = r" A settled outgoing Lightning event."]
    Send,
    #[doc = r" A source event in an internal Lightning transfer."]
    Transfer,
    #[doc = r" A source event in a same-wallet Lightning rebalance."]
    Rebalance,
    #[doc = r" A completed forwarding event."]
    Forward,
}

impl LightningActivityKind {
    pub(super) const fn facts(self) -> (&'static str, bool) {
        match self {
            Self::Receive => ("lightning.receive", true),
            Self::Send => ("lightning.send", true),
            Self::Transfer => ("lightning.transfer", false),
            Self::Rebalance => ("lightning.rebalance", false),
            Self::Forward => ("lightning.forward", true),
        }
    }
}

#[doc = r" On-chain Lightning channel lifecycle activity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChannelActivityKind {
    #[doc = r" An on-chain contribution to a Lightning channel."]
    Open,
    #[doc = r" An initial unconditional transfer to a channel peer."]
    Push,
    #[doc = r" A proven change to channel funding."]
    Splice,
    #[doc = r" A channel commitment or cooperative close."]
    Close,
    #[doc = r" An on-chain HTLC success or timeout resolution."]
    HtlcResolution,
    #[doc = r" A resolved Lightning claim swept to a wallet."]
    Sweep,
    #[doc = r" A proven anchor contribution to package fees."]
    Anchor,
    #[doc = r" A breach remedy distinguishing owned principal and penalty proceeds."]
    Penalty,
    #[doc = r" Channel balance a peer took by penalizing a revoked commitment this side"]
    #[doc = r" published."]
    PenaltyLoss,
    #[doc = r" A proven dust or millisatoshi rounding loss."]
    Rounding,
}

impl ChannelActivityKind {
    pub(super) const fn facts(self) -> (&'static str, bool) {
        match self {
            Self::Open => ("channel.open", false),
            Self::Push => ("channel.push", true),
            Self::Splice => ("channel.splice", false),
            Self::Close => ("channel.close", true),
            Self::HtlcResolution => ("channel.htlc_resolution", false),
            Self::Sweep => ("channel.sweep", false),
            Self::Anchor => ("channel.anchor", false),
            Self::Penalty => ("channel.penalty", true),
            Self::PenaltyLoss => ("channel.penalty_loss", true),
            Self::Rounding => ("channel.rounding", false),
        }
    }
}

#[doc = r" Managed custodian account activity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ManagedActivityKind {
    #[doc = r" Value credited to a managed account."]
    Receive,
    #[doc = r" Value debited from a managed account."]
    Send,
    #[doc = r" A source event in a transfer involving managed custody."]
    Transfer,
    #[doc = r" Mining rewards credited to a managed account."]
    MiningPayout,
    #[doc = r" Interest credited to a managed account."]
    InterestPayout,
}

impl ManagedActivityKind {
    pub(super) const fn facts(self) -> (&'static str, bool) {
        match self {
            Self::Receive => ("managed.receive", true),
            Self::Send => ("managed.send", true),
            Self::Transfer => ("managed.transfer", false),
            Self::MiningPayout => ("managed.mining_payout", true),
            Self::InterestPayout => ("managed.interest_payout", true),
        }
    }
}

#[doc = r" Liquid wallet asset activity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LiquidActivityKind {
    #[doc = r" A proven Liquid asset receipt."]
    Receive,
    #[doc = r" A proven Liquid asset payment."]
    Send,
    #[doc = r" A transfer between owned Liquid wallets."]
    Transfer,
    #[doc = r" A consolidation within one Liquid wallet."]
    Consolidation,
    #[doc = r" A verified Liquid asset issuance or reissuance."]
    Issuance,
    #[doc = "An explicitly bound cross-chain peg."]
    Peg,
}

impl LiquidActivityKind {
    pub(super) const fn facts(self) -> (&'static str, bool) {
        match self {
            Self::Peg => ("liquid.peg", false),
            Self::Receive => ("liquid.receive", true),
            Self::Send => ("liquid.send", true),
            Self::Transfer => ("liquid.transfer", false),
            Self::Consolidation => ("liquid.consolidation", false),
            Self::Issuance => ("liquid.issuance", true),
        }
    }
}

impl From<BitcoinActivityKind> for ActivityKind {
    fn from(activity: BitcoinActivityKind) -> Self {
        Self::Bitcoin(activity)
    }
}

impl From<LightningActivityKind> for ActivityKind {
    fn from(activity: LightningActivityKind) -> Self {
        Self::Lightning(activity)
    }
}

impl From<ChannelActivityKind> for ActivityKind {
    fn from(activity: ChannelActivityKind) -> Self {
        Self::Channel(activity)
    }
}
