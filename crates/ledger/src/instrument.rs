#![doc = r" Instruments: the wallet, channel, bank account or unattributed position of a connection that a posting moves."]

use thiserror::Error;

use crate::ConnectionId;

#[doc = r" The largest provider key an instrument carries, in bytes."]
#[doc = r""]
#[doc = r" A channel funding outpoint takes 36 bytes and a bank account UUID at most 36; the cap"]
#[doc = r" keeps [`Instrument`] a small `Copy` value usable as a balance dimension."]
pub const MAX_INSTRUMENT_KEY_BYTES: usize = 48;

#[doc = r" What kind of position within a connection an instrument is."]
#[non_exhaustive]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum InstrumentKind {
    #[doc = r" The onchain wallet of a standalone wallet connection."]
    Wallet,
    #[doc = r" The onchain wallet of a Lightning node connection."]
    NodeWallet,
    #[doc = r" One Lightning channel, keyed by its funding outpoint."]
    Channel,
    #[doc = r" One managed deposit account, keyed by the provider's account identifier."]
    DepositAccount,
    #[doc = r" One managed credit account, keyed by the provider's account identifier."]
    CreditAccount,
    #[doc = r" Activity whose position within the connection the source does not report."]
    Unattributed,
}

impl InstrumentKind {
    #[doc = r" Every kind, in stable code order."]
    pub const ALL: [Self; 6] = [
        Self::Wallet,
        Self::NodeWallet,
        Self::Channel,
        Self::DepositAccount,
        Self::CreditAccount,
        Self::Unattributed,
    ];

    #[doc = r" Returns the stable lowercase label for this kind."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wallet => "wallet",
            Self::NodeWallet => "node_wallet",
            Self::Channel => "channel",
            Self::DepositAccount => "deposit_account",
            Self::CreditAccount => "credit_account",
            Self::Unattributed => "unattributed",
        }
    }

    #[doc = r" Returns the stable storage code for this kind."]
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Wallet => 0,
            Self::NodeWallet => 1,
            Self::Channel => 2,
            Self::DepositAccount => 3,
            Self::CreditAccount => 4,
            Self::Unattributed => 5,
        }
    }

    #[doc = r" Returns the kind stored under `code`, if any."]
    #[must_use]
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }

    #[doc = r" Whether this kind is one per connection and carries an empty provider key."]
    #[must_use]
    pub const fn is_singleton(self) -> bool {
        matches!(self, Self::Wallet | Self::NodeWallet | Self::Unattributed)
    }
}

#[doc = r" A provider key that does not fit its instrument kind."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum InstrumentError {
    #[doc = r" A one-per-connection kind was given a provider key."]
    #[error("a {kind} instrument has no provider key")]
    UnexpectedKey {
        #[doc = r" The singleton kind's label."]
        kind: &'static str,
    },
    #[doc = r" A keyed kind was given no provider key."]
    #[error("a {kind} instrument needs a provider key")]
    MissingKey {
        #[doc = r" The keyed kind's label."]
        kind: &'static str,
    },
    #[doc = r" The provider key is longer than [`MAX_INSTRUMENT_KEY_BYTES`]."]
    #[error("an instrument provider key has {length} bytes; at most 48 are allowed")]
    KeyTooLong {
        #[doc = r" The rejected key length."]
        length: usize,
    },
}

#[doc = r" One position within a connection: its kind and the provider's key for it."]
#[doc = r""]
#[doc = r" Identity is the connection, kind and key. Labels are source facts kept beside"]
#[doc = r" the instrument by storage and never part of its identity."]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instrument {
    connection_id: ConnectionId,
    kind: InstrumentKind,
    key_length: u8,
    key: [u8; MAX_INSTRUMENT_KEY_BYTES],
}

impl Instrument {
    #[doc = r" Validates an instrument from its connection, kind and provider key."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`InstrumentError`] when a singleton kind has a key, a keyed kind"]
    #[doc = r" has none, or the key is longer than [`MAX_INSTRUMENT_KEY_BYTES`]."]
    pub fn try_new(
        connection_id: ConnectionId,
        kind: InstrumentKind,
        provider_key: &[u8],
    ) -> Result<Self, InstrumentError> {
        match (kind.is_singleton(), provider_key.is_empty()) {
            (true, false) => {
                return Err(InstrumentError::UnexpectedKey {
                    kind: kind.as_str(),
                });
            }
            (false, true) => {
                return Err(InstrumentError::MissingKey {
                    kind: kind.as_str(),
                });
            }
            (true, true) | (false, false) => {}
        }
        let too_long = InstrumentError::KeyTooLong {
            length: provider_key.len(),
        };
        let mut key = [0; MAX_INSTRUMENT_KEY_BYTES];
        key.get_mut(..provider_key.len())
            .ok_or(too_long)?
            .copy_from_slice(provider_key);
        let Ok(key_length) = u8::try_from(provider_key.len()) else {
            return Err(too_long);
        };
        Ok(Self {
            connection_id,
            kind,
            key_length,
            key,
        })
    }

    #[doc = r" The onchain wallet of a standalone wallet connection."]
    #[must_use]
    pub const fn wallet(connection_id: ConnectionId) -> Self {
        Self::singleton(connection_id, InstrumentKind::Wallet)
    }

    #[doc = r" The onchain wallet of a Lightning node connection."]
    #[must_use]
    pub const fn node_wallet(connection_id: ConnectionId) -> Self {
        Self::singleton(connection_id, InstrumentKind::NodeWallet)
    }

    #[doc = r" The connection's activity whose position the source does not report."]
    #[must_use]
    pub const fn unattributed(connection_id: ConnectionId) -> Self {
        Self::singleton(connection_id, InstrumentKind::Unattributed)
    }

    #[doc = r" The channel of `connection_id` whose 36-byte funding key (txid then big-endian vout) is `funding_key`."]
    #[must_use]
    pub fn channel(connection_id: ConnectionId, funding_key: [u8; 36]) -> Self {
        let mut instrument = Self::singleton(connection_id, InstrumentKind::Channel);
        let (head, _) = instrument.key.split_at_mut(36);
        head.copy_from_slice(&funding_key);
        instrument.key_length = 36;
        instrument
    }

    const fn singleton(connection_id: ConnectionId, kind: InstrumentKind) -> Self {
        Self {
            connection_id,
            kind,
            key_length: 0,
            key: [0; MAX_INSTRUMENT_KEY_BYTES],
        }
    }

    #[doc = r" Returns the connection this instrument belongs to."]
    #[must_use]
    pub const fn connection_id(&self) -> ConnectionId {
        self.connection_id
    }

    #[doc = r" Returns the instrument's kind."]
    #[must_use]
    pub const fn kind(&self) -> InstrumentKind {
        self.kind
    }

    #[doc = r" Returns the provider key: empty for singleton kinds."]
    #[must_use]
    pub fn provider_key(&self) -> &[u8] {
        self.key
            .get(..usize::from(self.key_length))
            .unwrap_or_default()
    }
}

impl Instrument {
    #[doc = r" The provider's own identifier of this instrument within its connection: a channel's funding"]
    #[doc = r" outpoint as `txid:vout`, an account's provider identifier, or empty for singleton kinds."]
    #[must_use]
    pub fn reference(&self) -> String {
        let key = self.provider_key();
        match (self.kind, key.split_first_chunk::<32>()) {
            (InstrumentKind::Channel, Some((txid, vout))) => {
                let vout = vout
                    .iter()
                    .fold(0_u32, |value, byte| (value << 8) | u32::from(*byte));
                let mut txid = *txid;
                txid.reverse();
                format!("{}:{vout}", Hex(&txid))
            }
            _ => String::from_utf8(key.to_vec())
                .unwrap_or_else(|binary| Hex(binary.as_bytes()).to_string()),
        }
    }
}

struct Hex<'bytes>(&'bytes [u8]);

impl std::fmt::Display for Hex<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.chunks(16).try_for_each(|chunk| {
            let value = chunk
                .iter()
                .fold(0_u128, |value, byte| (value << 8) | u128::from(*byte));
            let width = chunk.len().saturating_mul(2);
            write!(formatter, "{value:0width$x}")
        })
    }
}

impl std::fmt::Debug for Instrument {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Instrument")
            .field("connection_id", &self.connection_id)
            .field("kind", &self.kind)
            .field("provider_key", &self.provider_key())
            .finish_non_exhaustive()
    }
}

