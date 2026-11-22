#![doc = "Source protocol and dataset kinds."]
use super::{Deserialize, Deserializer, Error, Serialize, de};

#[doc = r" A source protocol family."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceProtocol {
    #[doc = r" Core Lightning JSON-RPC."]
    Cln,
    #[doc = r" Lightning Network Daemon gRPC/REST schemas."]
    Lnd,
    #[doc = r" Nostr Wallet Connect NIP-47 with reviewed NWC-05/NWC-09 semantics."]
    Nwc,
    #[doc = r" ACINQ Phoenixd native read API; current payment rows are review-only."]
    Phoenixd,
    #[doc = r" Mapped Lightning node CSV exports."]
    LightningCsv,
}

#[doc = r" A logical source dataset."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum DatasetKind {
    #[doc = r" Routed forwarding events."]
    Forwards = 1,
    #[doc = r" Outgoing payments."]
    Payments = 2,
    #[doc = r" Incoming invoices."]
    Invoices = 3,
    #[doc = r" Open and closed channel evidence."]
    Channels = 4,
    #[doc = r" On-chain transaction evidence."]
    Transactions = 5,
    #[doc = r" Core Lightning channel-account coin movement assertions."]
    ChannelMovements = 6,
    #[doc = r" Core Lightning chain-account coin movement assertions."]
    ChainMovements = 7,
    #[doc = r" LND's current open-channel snapshot."]
    OpenChannels = 8,
    #[doc = r" LND's current closed-channel snapshot."]
    ClosedChannels = 9,
}

impl DatasetKind {
    #[doc = r" Returns the stable snake-case label."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Forwards => "forwards",
            Self::Payments => "payments",
            Self::Invoices => "invoices",
            Self::Channels => "channels",
            Self::Transactions => "transactions",
            Self::ChannelMovements => "channel_movements",
            Self::ChainMovements => "chain_movements",
            Self::OpenChannels => "open_channels",
            Self::ClosedChannels => "closed_channels",
        }
    }
}

impl SourceProtocol {
    #[doc = r" Returns the stable snake-case label."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cln => "cln",
            Self::Lnd => "lnd",
            Self::Nwc => "nwc",
            Self::Phoenixd => "phoenixd",
            Self::LightningCsv => "lightning_csv",
        }
    }
}

#[doc = r" A nanosecond-capable Unix timestamp."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Timestamp {
    seconds: i64,
    nanoseconds: u32,
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repr {
            seconds: i64,
            nanoseconds: u32,
        }

        let value = Repr::deserialize(deserializer)?;
        Self::new(value.seconds, value.nanoseconds).map_err(de::Error::custom)
    }
}

#[doc = r" A timestamp validation error."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TimestampError {
    #[doc = r" Nanoseconds are outside one second."]
    #[error("timestamp nanoseconds {nanoseconds} must be less than 1000000000")]
    InvalidNanoseconds {
        #[doc = r" The invalid subsecond value."]
        nanoseconds: u32,
    },
}

impl Timestamp {
    #[doc = r" Constructs a validated Unix timestamp."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`TimestampError`] when `nanoseconds` is outside one second."]
    pub const fn new(seconds: i64, nanoseconds: u32) -> Result<Self, TimestampError> {
        if nanoseconds >= 1_000_000_000 {
            return Err(TimestampError::InvalidNanoseconds { nanoseconds });
        }
        Ok(Self {
            seconds,
            nanoseconds,
        })
    }

    #[doc = r" Returns whole Unix seconds."]
    #[must_use]
    pub const fn seconds(self) -> i64 {
        self.seconds
    }

    #[doc = r" Returns nanoseconds within the second."]
    #[must_use]
    pub const fn nanoseconds(self) -> u32 {
        self.nanoseconds
    }
}
