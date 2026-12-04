#![doc = "`SyncEvidenceReason`: closed secret-free reasons sync evidence was refused."]

use std::fmt;

#[doc = "Closed, secret-free reason retained or returned sync evidence was refused.\n"]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyncEvidenceReason {
    #[doc = "A response to the named request exceeded the response byte limit.\n"]
    ResponseTooLarge {
        #[doc = "Provider request that produced the response.\n"]
        request: &'static str,
    },
    #[doc = "A response to the named request was not a valid answer.\n"]
    ResponseUnreadable {
        #[doc = "Provider request that produced the response.\n"]
        request: &'static str,
    },
    #[doc = "A returned record was rejected while it was converted to archive columns.\n"]
    RecordRejected,
    #[doc = "The sync session has no current run to continue.\n"]
    NotStarted,
    #[doc = "The authenticated LNC peer did not match the paired node.\n"]
    TransportAuthority,
    #[doc = "A channel record named funding data the chain lookup refused.\n"]
    ChannelFunding,
}

impl fmt::Display for SyncEvidenceReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::ResponseTooLarge { request } => write!(
                formatter,
                "the {request} response exceeded the response byte limit; report this error with the node version"
            ),
            Self::ResponseUnreadable { request } => write!(
                formatter,
                "the {request} response is not a valid answer; check the node version and that the credential allows this request"
            ),
            Self::RecordRejected => formatter.write_str(
                "a returned record was rejected; sync again and report this error if it persists",
            ),
            Self::NotStarted => {
                formatter.write_str("the sync session has no current run; retry the connection sync")
            }
            Self::TransportAuthority => formatter
                .write_str("the authenticated LNC peer did not match the paired node; pair the node again"),
            Self::ChannelFunding => formatter.write_str(
                "a channel record named funding data the chain lookup refused; check the connection's on-chain source",
            ),
        }
    }
}
