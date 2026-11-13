#![doc = "Validation of wallet definition limits and definition inputs."]

use super::{NormalizedMember, WalletConnectionError};
use crate::connections::{ConfigurationRejection, reject};
use clams_bitcoin_wallet::definition::DefinitionLimits;
use clams_storage_sqlite::api::catalogue::{
    ConfigurationReason, ConfigurationRule, FieldProblem, MAX_CONNECTION_SETTINGS_BYTES,
    MAX_WALLET_BATCH_SIZE, MAX_WALLET_DEFINITION_BYTES, MAX_WALLET_DEFINITIONS,
};

pub(super) fn definition_limits() -> Result<DefinitionLimits, WalletConnectionError> {
    DefinitionLimits::try_new(
        MAX_WALLET_DEFINITION_BYTES,
        MAX_WALLET_DEFINITIONS,
        MAX_WALLET_BATCH_SIZE,
    )
    .map_err(WalletConnectionError::rejected)
}

pub(super) fn validate_definition_inputs<T: serde::Serialize>(
    lengths: impl IntoIterator<Item = usize>,
    complete: &T,
) -> Result<(), WalletConnectionError> {
    let too_large = ConfigurationRule::SettingsTooLarge {
        max_bytes: MAX_CONNECTION_SETTINGS_BYTES,
    };
    let mut total = 0_usize;
    for length in lengths {
        if length > MAX_WALLET_DEFINITION_BYTES {
            return reject(ConfigurationReason::field(
                "definitions",
                FieldProblem::Text {
                    max_bytes: MAX_WALLET_DEFINITION_BYTES,
                },
            ));
        }
        total = total
            .checked_add(length)
            .ok_or(ConfigurationRejection::from(too_large))?;
        if total > MAX_CONNECTION_SETTINGS_BYTES {
            return reject(too_large);
        }
    }
    if serde_json::to_vec(complete)
        .map_err(WalletConnectionError::rejected)?
        .len()
        > MAX_CONNECTION_SETTINGS_BYTES
    {
        return reject(too_large);
    }
    Ok(())
}

pub(super) fn reject_overlapping_ranges(
    members: &[NormalizedMember],
) -> Result<(), WalletConnectionError> {
    let mut ranges = std::collections::BTreeMap::<_, Vec<(u32, u32)>>::new();
    for member in members {
        ranges
            .entry(member.member.id())
            .or_default()
            .push((member.target.start, member.target.end));
    }
    for windows in ranges.values_mut() {
        windows.sort_unstable();
        for pair in windows.windows(2) {
            let [(_, previous_end), (next_start, _)] = pair else {
                return Err(WalletConnectionError::InvalidConfiguration);
            };
            if previous_end > next_start {
                return reject(ConfigurationRule::OverlappingTargetRanges);
            }
        }
    }
    Ok(())
}
