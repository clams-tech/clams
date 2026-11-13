#![doc = r" LND gRPC's retained source and normalization identity."]

use crate::NormalizationVersion;
use crate::{SourceProtocol, SourceVersion};

#[doc = r" Exact source API label for retained LND gRPC records."]
const API: &str = "lnd-grpc-current-state-v1";

pub(crate) fn source_version() -> SourceVersion {
    SourceVersion {
        protocol: SourceProtocol::Lnd,
        api: API.into(),
        record: 1,
    }
}

pub(crate) const fn normalization_version() -> NormalizationVersion {
    NormalizationVersion {
        decoder: crate::CURRENT_DECODER_VERSION,
        schema: 1,
        policy: 1,
        ownership: 1,
    }
}
