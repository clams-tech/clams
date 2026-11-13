#![doc = r" Exact source-native CLN chain movement input."]
use super::ArchiveEvidence;
use clams_source::OriginalPayload;
use serde::{Deserialize, Serialize};

#[doc = r" Exact source-native CLN chain movement, retained before interpretation."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChainMovementInput {
    #[doc = r" Source and native stream/index identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Original `listchainmoves` row."]
    pub payload: OriginalPayload,
}
