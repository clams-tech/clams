#![doc = r" Conversion of retained funding applications into the shared pure preparer."]
#![doc = r""]
#![doc = r" This module deliberately has no accounting logic. It only joins the"]
#![doc = r" retained application with the ordinary transaction evidence indexes and"]
#![doc = r" translates the storage DTOs into the core funding contract."]

use super::super::{BitcoinArchiveOptions, records};
use super::{evidence, outpoint, prepare_evidence};
use crate::projection::process_bitcoin::EvidenceGroup;
use clams_bitcoin::archive::{
    FundingChannelBindingInput, FundingFeeSourceInput, FundingFeeTreatmentInput,
    FundingPartyScopeInput, FundingPushTreatmentInput, FundingTermsInput,
};
use clams_bitcoin::funding::{FundingContribution, FundingObservation, FundingTerms};
use clams_core::{
    funding::{FundingChannelBinding, FundingFeeBinding, FundingPartyBinding},
    transaction::{PreparedFundingApplication, prepare_funding_transaction},
};
use clams_journal::channel::{ChannelParty, FeeAllocation, FeeSource, FeeTreatment, PushTreatment};

pub(in crate::projection::bitcoin) fn prepare_with_claims(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
) -> Result<clams_core::funding::FundingPreparationDisposition, String> {
    let applications = group
        .records
        .iter()
        .filter_map(records::funding_application)
        .filter(|value| records::targets_txid(&value.txid, txid))
        .collect::<Vec<_>>();
    let [application] = applications.as_slice() else {
        return Err("funding group must contain exactly one application".into());
    };
    clams_bitcoin::archive::validate_funding_application(
        application,
        clams_bitcoin::archive::FundingApplicationLimits::default(),
    )
    .map_err(|error| format!("retained funding application is invalid: {error}"))?;
    if !records::targets_txid(&application.txid, txid) {
        return Err("funding application transaction identity differs from group".into());
    }
    if !application.claims.is_empty() {
        return Err("funding claim recognition receipts are missing or mismatched".into());
    }

    let input = prepare_evidence(group, txid, options, true)?;
    let protocol = application
        .protocol
        .iter()
        .map(protocol_observation)
        .collect::<Result<Vec<_>, _>>()?;
    let channels = application
        .channels
        .iter()
        .map(channel_binding)
        .collect::<Result<Vec<_>, _>>()?;
    let fees = application
        .fees
        .iter()
        .map(fee_binding)
        .collect::<Result<Vec<_>, _>>()?;
    let observed = evidence(&application.observed_transaction)?;
    let active_spend = super::active::selection(application.active_spend.as_deref())?;
    prepare_funding_transaction(
        &input,
        PreparedFundingApplication {
            active_spend: active_spend.as_ref(),
            observed: &observed,
            protocol: &protocol,
            channels: &channels,
            fees: &fees,
        },
        options.asset,
        options.preparation,
        clams_core::funding::FundingProcessingLimits::default(),
    )
    .map_err(|error| error.to_string())
}

fn protocol_observation(
    input: &clams_bitcoin::archive::FundingProtocolInput,
) -> Result<FundingObservation, String> {
    Ok(FundingObservation {
        evidence: evidence(&input.evidence)?,
        outpoint: outpoint(&input.outpoint)?,
        funding_keys: input.funding_keys,
        terms: input.terms.as_ref().map(terms),
    })
}

const fn terms(input: &FundingTermsInput) -> FundingTerms {
    match input {
        FundingTermsInput::V1 { funder, push_msat } => FundingTerms::V1 {
            funder: *funder,
            push_msat: *push_msat,
        },
        FundingTermsInput::V2 { contributions } => FundingTerms::V2 {
            contributions: [
                FundingContribution {
                    funding_key: contributions[0].funding_key,
                    amount_sat: contributions[0].amount_sat,
                },
                FundingContribution {
                    funding_key: contributions[1].funding_key,
                    amount_sat: contributions[1].amount_sat,
                },
            ],
        },
    }
}

fn channel_binding(input: &FundingChannelBindingInput) -> Result<FundingChannelBinding, String> {
    let parties = [
        party_binding(&input.parties[0])?,
        party_binding(&input.parties[1])?,
    ];
    Ok(FundingChannelBinding {
        outpoint: outpoint(&input.outpoint)?,
        parties,
        push_treatment: push_treatment(input.push_treatment),
        policy_evidence: evidence(&input.policy_evidence)?,
    })
}

fn party_binding(
    input: &clams_bitcoin::archive::FundingPartyBindingInput,
) -> Result<FundingPartyBinding, String> {
    Ok(FundingPartyBinding {
        funding_key: input.funding_key,
        party: party_scope(&input.party),
        evidence: evidence(&input.evidence)?,
    })
}

const fn party_scope(input: &FundingPartyScopeInput) -> ChannelParty {
    match input {
        FundingPartyScopeInput::Owned {
            lightning_wallet,
            onchain_wallet,
        } => ChannelParty::Owned {
            lightning_wallet: *lightning_wallet,
            onchain_wallet: *onchain_wallet,
        },
        FundingPartyScopeInput::External => ChannelParty::External,
        FundingPartyScopeInput::Unknown => ChannelParty::Unknown,
    }
}

const fn push_treatment(input: FundingPushTreatmentInput) -> PushTreatment {
    match input {
        FundingPushTreatmentInput::Counterparty => PushTreatment::Counterparty,
        FundingPushTreatmentInput::LiquidityFee => PushTreatment::LiquidityFee,
    }
}

fn fee_binding(
    input: &clams_bitcoin::archive::FundingFeeBindingInput,
) -> Result<FundingFeeBinding, String> {
    Ok(FundingFeeBinding {
        allocation: FeeAllocation {
            source: match input.source {
                FundingFeeSourceInput::Wallet(wallet) => FeeSource::Wallet(wallet),
                FundingFeeSourceInput::External => FeeSource::External,
                FundingFeeSourceInput::Unknown => FeeSource::Unknown,
            },
            treatment: match input.treatment {
                FundingFeeTreatmentInput::Mining => FeeTreatment::Mining,
                FundingFeeTreatmentInput::Burn => FeeTreatment::Burn,
            },
            amount_msats: input.amount_msats,
        },
        evidence: evidence(&input.evidence)?,
    })
}
