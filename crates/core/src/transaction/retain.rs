#![doc = "Owned copies of the transaction inputs that routing classification compares."]
use clams_source::routing::decode_channel_record;

use super::{
    DecodedChannel, RoutingInputs, TransactionObservationAudit, TransactionProcessingLimits,
    TransactionRequest,
};

pub(super) fn inputs(
    request: &TransactionRequest<'_>,
    limits: TransactionProcessingLimits,
) -> RoutingInputs {
    RoutingInputs {
        observations: request
            .observations
            .iter()
            .map(|observation| TransactionObservationAudit {
                transaction: observation.transaction().clone(),
                observed: observation.observed().clone(),
                confirmation: observation.confirmation(),
                input_purposes: observation.input_purposes().to_vec(),
                output_purposes: observation.output_purposes().to_vec(),
            })
            .collect(),
        prevouts: request
            .prevouts
            .records()
            .iter()
            .map(|record| TransactionObservationAudit {
                transaction: record.transaction().clone(),
                observed: record.evidence().clone(),
                confirmation: record.confirmation(),
                input_purposes: Vec::new(),
                output_purposes: Vec::new(),
            })
            .collect(),
        channels: request
            .channels
            .iter()
            .map(|channel| DecodedChannel {
                network: channel.network,
                observed: channel.observed.clone(),
                kind: channel.kind,
                payload: channel.payload.clone(),
                decoded: decode_channel_record(
                    channel.payload,
                    channel.kind,
                    limits.max_native_record_bytes,
                ),
            })
            .collect(),
    }
}
