#![doc = r" Immutable sync identity and original payload of one archive record."]
use clams_bitcoin::archive::{
    ArchiveEvidence, BitcoinArchiveRecord, ChainMovementInput, ChannelInput, ConfirmationInput,
    CoverageInput, FundingApplicationInput, NativeTransactionInput, OwnershipInput,
    PreviousTransactionInput, PurposeInput, SpendSetInput, SpentOutputsInput, SupportInput,
    TransactionInput,
};

#[doc = r" Immutable sync identity and original payload of one non-scope archive record."]
pub(crate) fn provenance(
    record: &BitcoinArchiveRecord,
) -> Option<(&ArchiveEvidence, &clams_source::OriginalPayload)> {
    Some(match record {
        BitcoinArchiveRecord::Scope(_) => return None,
        BitcoinArchiveRecord::NativeTransaction(NativeTransactionInput {
            evidence,
            payload,
            ..
        })
        | BitcoinArchiveRecord::Transaction(TransactionInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::PreviousTransaction(PreviousTransactionInput {
            evidence,
            payload,
            ..
        })
        | BitcoinArchiveRecord::SpentOutputs(SpentOutputsInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::Ownership(OwnershipInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::Purpose(PurposeInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::Confirmation(ConfirmationInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::Channel(ChannelInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::ChannelCoverage(CoverageInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::SpendSet(SpendSetInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::Support(SupportInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::ChainMovement(ChainMovementInput {
            evidence, payload, ..
        })
        | BitcoinArchiveRecord::FundingApplication(FundingApplicationInput {
            evidence,
            original: payload,
            ..
        }) => (evidence, payload),
        BitcoinArchiveRecord::ClosingApplication(input) => (&input.evidence, &input.original),
    })
}
