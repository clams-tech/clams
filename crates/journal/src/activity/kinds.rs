#![doc = "The closed set of activity kinds and their stable names."]
use super::{
    BitcoinActivityKind, ChannelActivityKind, Error, FromStr, LightningActivityKind,
    LiquidActivityKind, ManagedActivityKind, fmt,
};

#[doc = r" The economic activity established before choosing any accounts."]
#[doc = r""]
#[doc = r" Variants group activities by settlement domain. Derived ordering follows"]
#[doc = r" the declaration order of the groups and then of their members."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActivityKind {
    #[doc = r" On-chain Bitcoin wallet activity."]
    Bitcoin(BitcoinActivityKind),
    #[doc = r" Off-chain Lightning payment activity."]
    Lightning(LightningActivityKind),
    #[doc = r" On-chain Lightning channel lifecycle activity."]
    Channel(ChannelActivityKind),
    #[doc = r" Managed custodian account activity."]
    Managed(ManagedActivityKind),
    #[doc = r" An individual exchange fill with independently balanced asset legs."]
    Trade,
    #[doc = r" Liquid wallet asset activity."]
    Liquid(LiquidActivityKind),
}
impl ActivityKind {
    #[doc = r" All supported activity selectors."]
    pub const ALL: [Self; 32] = [
        Self::Bitcoin(BitcoinActivityKind::Receive),
        Self::Bitcoin(BitcoinActivityKind::Send),
        Self::Bitcoin(BitcoinActivityKind::Transfer),
        Self::Bitcoin(BitcoinActivityKind::Consolidation),
        Self::Bitcoin(BitcoinActivityKind::Mining),
        Self::Lightning(LightningActivityKind::Receive),
        Self::Lightning(LightningActivityKind::Send),
        Self::Lightning(LightningActivityKind::Transfer),
        Self::Lightning(LightningActivityKind::Rebalance),
        Self::Lightning(LightningActivityKind::Forward),
        Self::Channel(ChannelActivityKind::Open),
        Self::Channel(ChannelActivityKind::Push),
        Self::Channel(ChannelActivityKind::Splice),
        Self::Channel(ChannelActivityKind::Close),
        Self::Channel(ChannelActivityKind::HtlcResolution),
        Self::Channel(ChannelActivityKind::Sweep),
        Self::Channel(ChannelActivityKind::Anchor),
        Self::Channel(ChannelActivityKind::Penalty),
        Self::Channel(ChannelActivityKind::PenaltyLoss),
        Self::Channel(ChannelActivityKind::Rounding),
        Self::Managed(ManagedActivityKind::Receive),
        Self::Managed(ManagedActivityKind::Send),
        Self::Managed(ManagedActivityKind::Transfer),
        Self::Managed(ManagedActivityKind::MiningPayout),
        Self::Managed(ManagedActivityKind::InterestPayout),
        Self::Trade,
        Self::Liquid(LiquidActivityKind::Receive),
        Self::Liquid(LiquidActivityKind::Send),
        Self::Liquid(LiquidActivityKind::Transfer),
        Self::Liquid(LiquidActivityKind::Consolidation),
        Self::Liquid(LiquidActivityKind::Issuance),
        Self::Liquid(LiquidActivityKind::Peg),
    ];

    const fn facts(self) -> (&'static str, bool) {
        match self {
            Self::Bitcoin(activity) => activity.facts(),
            Self::Lightning(activity) => activity.facts(),
            Self::Channel(activity) => activity.facts(),
            Self::Managed(activity) => activity.facts(),
            Self::Trade => ("trade", false),
            Self::Liquid(activity) => activity.facts(),
        }
    }

    #[doc = r" Returns the stable configuration label."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.facts().0
    }

    #[doc = r" Whether this activity may have an external counterparty counterleg."]
    #[must_use]
    pub const fn supports_counterparty(self) -> bool {
        self.facts().1
    }

    #[doc = r" Whether this activity may separately record an invoice overpayment."]
    #[must_use]
    pub const fn supports_overpayment(self) -> bool {
        matches!(self, Self::Lightning(LightningActivityKind::Receive))
    }

    #[doc = r" Whether this activity may separately record a received opening push."]
    #[must_use]
    pub const fn supports_received_push(self) -> bool {
        matches!(self, Self::Channel(ChannelActivityKind::Push))
    }

    #[doc = r" Whether a configured role is meaningful for this activity."]
    #[must_use]
    pub const fn supports_role(self, role: AccountRole) -> bool {
        match role {
            AccountRole::Counterparty => self.supports_counterparty(),
            AccountRole::Overpayment => self.supports_overpayment(),
            AccountRole::ReceivedPush => self.supports_received_push(),
            AccountRole::WalletAsset
            | AccountRole::LightningAsset
            | AccountRole::Managed(_)
            | AccountRole::LiquidAsset
            | AccountRole::ChannelCloseClearing
            | AccountRole::ChannelClaim
            | AccountRole::TradeClearing
            | AccountRole::InternalTransfer
            | AccountRole::Fee
            | AccountRole::LiquidityFee
            | AccountRole::OnChainFee
            | AccountRole::Burn => true,
        }
    }
}
impl fmt::Display for ActivityKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}
#[doc = r" An unsupported activity label in caller input."]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("unknown activity '{}'", .value.escape_debug())]
pub struct ActivityKindError {
    pub(super) value: String,
}
impl ActivityKindError {
    #[doc = r" The rejected activity label."]
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}
impl FromStr for ActivityKind {
    type Err = ActivityKindError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|activity| activity.as_str() == value)
            .ok_or_else(|| ActivityKindError {
                value: value.to_owned(),
            })
    }
}
#[doc = r" What a managed provider holds for the owner, each with its own account role."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ManagedHolding {
    #[doc = r" Assets a custodian holds, such as an exchange or custodial wallet balance."]
    Custody,
    #[doc = r" One deposit account, such as a bank checking or savings account."]
    Deposit,
    #[doc = r" One credit account, such as a credit card, whose balance the owner owes."]
    Credit,
}

impl ManagedHolding {
    const fn role_label(self) -> &'static str {
        match self {
            Self::Custody => "managed_asset",
            Self::Deposit => "managed_deposit",
            Self::Credit => "managed_credit",
        }
    }
}

#[doc = r" The account assignment needed by a posting, independent of its chosen account."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccountRole {
    #[doc = r" A wallet's on-chain Bitcoin asset movement."]
    WalletAsset,
    #[doc = r" A wallet's Lightning channel asset movement."]
    LightningAsset,
    #[doc = r" A balance movement at a managed provider: custody, a deposit account or a credit account."]
    Managed(ManagedHolding),
    #[doc = r" A Liquid wallet asset movement."]
    LiquidAsset,
    #[doc = r" An unsettled on-chain claim originating from a Lightning channel."]
    ChannelClaim,
    #[doc = r" Source-evidenced historical close value awaiting economic classification."]
    ChannelCloseClearing,
    #[doc = r" The independent counterleg of an asset exchanged in a trade."]
    TradeClearing,
    #[doc = r" Clearing for proven transfers between source settlement events."]
    InternalTransfer,
    #[doc = r" The external-direction counterleg; economic purpose requires explicit classification."]
    Counterparty,
    #[doc = r" A dedicated incurred-fee recognition posting."]
    Fee,
    #[doc = r" A dedicated recipient-side liquidity fee."]
    LiquidityFee,
    #[doc = r" A dedicated on-chain mining fee paid from a non-chain wallet."]
    OnChainFee,
    #[doc = r" A receipt above the requested amount, without presuming its purpose."]
    Overpayment,
    #[doc = r" An opening push received from a channel peer outside the accounting scope."]
    ReceivedPush,
    #[doc = r" An objectively established loss to an unspendable output."]
    Burn,
}
impl AccountRole {
    #[doc = r" Returns the stable snake-case label."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WalletAsset => "wallet_asset",
            Self::LightningAsset => "lightning_asset",
            Self::Managed(holding) => holding.role_label(),
            Self::LiquidAsset => "liquid_asset",
            Self::ChannelClaim => "channel_claim",
            Self::ChannelCloseClearing => "channel_close_clearing",
            Self::TradeClearing => "trade_clearing",
            Self::InternalTransfer => "internal_transfer",
            Self::Counterparty => "counterparty",
            Self::Fee => "fee",
            Self::LiquidityFee => "liquidity_fee",
            Self::OnChainFee => "on_chain_fee",
            Self::Overpayment => "overpayment",
            Self::ReceivedPush => "received_push",
            Self::Burn => "burn",
        }
    }
}
