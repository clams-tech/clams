#![doc = r" Read-only CLN method sets required by each Clams sync profile."]
const SETTLEMENT_METHODS: [&str; 4] = ["getinfo", "listinvoices", "listforwards", "listsendpays"];
const NATIVE_MOVEMENT_METHODS: [&str; 6] = [
    "getinfo",
    "listchannelmoves",
    "listchainmoves",
    "listinvoices",
    "listforwards",
    "listsendpays",
];
const PEER_CHANNEL_METHODS: [&str; 7] = [
    "getinfo",
    "listchannelmoves",
    "listchainmoves",
    "listpeerchannels",
    "listinvoices",
    "listforwards",
    "listsendpays",
];
const NATIVE_HISTORY_METHODS: [&str; 10] = [
    "getinfo",
    "listchannelmoves",
    "listchainmoves",
    "listpeerchannels",
    "listfunds",
    "listtransactions",
    "listclosedchannels",
    "listinvoices",
    "listforwards",
    "listsendpays",
];
#[doc = r" The read methods one sync profile calls."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClnReadProfile {
    #[doc = r" Settlement invoice, forward, and outgoing payment history."]
    SettlementHistory,
    #[doc = r" Settlement history plus native channel and chain coin movements."]
    SettlementAndNativeMovements,
    #[doc = r" Settlement history, native movements, and one current peer-channel snapshot."]
    SettlementAndNativeMovementsAndPeerChannels,
    #[doc = r" Settlement and movement history plus wallet, transaction and channel snapshots."]
    NativeHistory,
}

#[doc = r" Every method any profile calls, in profile order."]
pub(super) const ALL_METHODS: &[&str] = &NATIVE_HISTORY_METHODS;

impl ClnReadProfile {
    #[doc = r" The profile's stable configuration name."]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SettlementHistory => "settlement_history",
            Self::SettlementAndNativeMovements => "settlement_and_native_movements",
            Self::SettlementAndNativeMovementsAndPeerChannels => {
                "settlement_and_native_movements_and_peer_channels"
            }
            Self::NativeHistory => "native_history",
        }
    }

    pub(super) const fn methods(self) -> &'static [&'static str] {
        match self {
            Self::NativeHistory => &NATIVE_HISTORY_METHODS,
            Self::SettlementHistory => &SETTLEMENT_METHODS,
            Self::SettlementAndNativeMovements => &NATIVE_MOVEMENT_METHODS,
            Self::SettlementAndNativeMovementsAndPeerChannels => &PEER_CHANNEL_METHODS,
        }
    }
}
