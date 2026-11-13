#![doc = "Redacted Debug output for native channel observations and transaction requests."]
use std::fmt;

use super::{NativeChannelObservation, TransactionObservationAudit, TransactionRequest};

impl fmt::Debug for NativeChannelObservation<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NativeChannelObservation")
            .field("network", &self.network)
            .field("observed", &self.observed)
            .field("kind", &self.kind)
            .field("payload_bytes", &self.payload.bytes.len())
            .finish()
    }
}

impl fmt::Debug for TransactionObservationAudit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TransactionObservationAudit")
            .field("observed", &self.observed)
            .field("transaction_bytes", &self.transaction.total_size())
            .field("confirmation", &self.confirmation)
            .field("input_purpose_count", &self.input_purposes.len())
            .field("output_purpose_count", &self.output_purposes.len())
            .finish()
    }
}

impl fmt::Debug for TransactionRequest<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TransactionRequest")
            .field("txid", &self.txid)
            .field("scope", &self.scope)
            .field("observations", &self.observations.len())
            .field("prevouts", &self.prevouts.records().len())
            .field("spent_outputs", &self.prevouts.spent_records().len())
            .field("channels", &self.channels.len())
            .field("channel_index", &self.channel_index)
            .finish()
    }
}
