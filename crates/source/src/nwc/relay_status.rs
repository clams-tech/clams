#![doc = "NWC relay call failure, acknowledgement and close status."]
#[doc = r" Safe closed reason a relay call failed before a decrypted response."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RelayCallFailureKind {
    #[doc = r" Session is expired, poisoned, or exhausted."]
    #[error("NWC relay session is unavailable")]
    SessionUnavailable,
    #[doc = r" Checked explicit operation input was invalid."]
    #[error("invalid NWC relay call input")]
    InvalidInput,
    #[doc = r" Native request preparation failed before publication."]
    #[error("NWC request preparation failed")]
    Preparation,
    #[doc = r" Call stopped before request publication began."]
    #[error("NWC relay call stopped before publication")]
    BeforePublication,
    #[doc = r" Publication may have occurred; callers must not automatically retry."]
    #[error("NWC relay request publication is indeterminate")]
    Indeterminate,
    #[doc = r" Relay explicitly rejected the published event and no response arrived."]
    #[error("NWC relay rejected the published request")]
    RelayRejected,
    #[doc = r" Wallet response event was rejected before decoding."]
    #[error("NWC wallet response event was rejected")]
    EventRejected,
    #[doc = r" Relay messages disagreed after request publication began."]
    #[error("invalid NWC relay protocol sequence")]
    Protocol,
    #[doc = r" Relay requested unsupported NIP-42 authentication after publication began."]
    #[error("NWC relay requires unsupported NIP-42 authentication")]
    AuthenticationUnsupported,
}

#[doc = r" Relay acknowledgement observed for one exact published request event."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayAcknowledgement {
    #[doc = r" Matching relay `OK true` was observed."]
    Accepted,
    #[doc = r" Matching relay `OK false` was observed."]
    Rejected,
    #[doc = r" No matching acknowledgement arrived before completion stopped."]
    Missing,
}

#[doc = r" Status of the exact response subscription's Nostr `CLOSE` write."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayCloseStatus {
    #[doc = r" `CLOSE` was fully written and flushed."]
    Sent,
    #[doc = r" The `CLOSE` write or flush failed."]
    Failed,
    #[doc = r" The operation stopped before attempting `CLOSE`."]
    NotSent,
}
