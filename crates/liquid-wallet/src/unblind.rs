#![doc = r" Output unblinding for SLIP-77 descriptors with proof size bounds."]
use elements::UnblindError as NativeUnblindError;
use elements::{TxOut, TxOutWitness};
use thiserror::Error;

use crate::{DescriptorError, Slip77Descriptor};

#[doc = r" Native secp256k1-zkp maximum serialized rangeproof size."]
pub const MAX_RANGEPROOF_BYTES: usize = 5_134;
#[doc = r" Native secp256k1-zkp maximum serialized 256-input surjection-proof size."]
pub const MAX_SURJECTION_PROOF_BYTES: usize = 8_258;

static SECP: std::sync::LazyLock<elements::secp256k1_zkp::Secp256k1<elements::secp256k1_zkp::All>> =
    std::sync::LazyLock::new(elements::secp256k1_zkp::Secp256k1::new);

#[doc = r" Opened confidential Liquid output asset, value, and blinding factors."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UnblindedOutput {
    asset: [u8; 32],
    value: u64,
    asset_blinding_factor: [u8; 32],
    value_blinding_factor: [u8; 32],
}

impl UnblindedOutput {
    #[doc = r" Returns the 32-byte native Liquid asset identifier."]
    #[must_use]
    pub const fn asset(self) -> [u8; 32] {
        self.asset
    }

    #[doc = r" Returns the exact opened amount in satoshi-equivalent native units."]
    #[must_use]
    pub const fn value(self) -> u64 {
        self.value
    }

    #[doc = r" Returns the 32-byte asset blinding factor."]
    #[must_use]
    pub const fn asset_blinding_factor(self) -> [u8; 32] {
        self.asset_blinding_factor
    }

    #[doc = r" Returns the 32-byte value blinding factor."]
    #[must_use]
    pub const fn value_blinding_factor(self) -> [u8; 32] {
        self.value_blinding_factor
    }
}

impl Slip77Descriptor {
    #[doc = r" Opens a consensus-encoded Elements `TxOut` at an explicitly authorized descriptor index."]
    #[doc = r""]
    #[doc = r" The output script must match before private derivation or proof rewind."]
    #[doc = r" A successful result exposes exact sensitive opening material, but does"]
    #[doc = r" not prove ownership, full transaction balance/surjection validity,"]
    #[doc = r" confirmation, chain identity, source completeness, or economic policy."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns a distinct error for malformed output encoding, descriptor scope,"]
    #[doc = r" script mismatch, proof bounds, absent confidential fields, malformed"]
    #[doc = r" openings, and failed native proof rewind."]
    pub fn unblind_output(
        &self,
        index: u32,
        encoded_output: &[u8],
        encoded_witness: &[u8],
    ) -> Result<UnblindedOutput, UnblindError> {
        let mut output: TxOut =
            elements::encode::deserialize(encoded_output).or(Err(UnblindError::InvalidOutput))?;
        output.witness = elements::encode::deserialize::<TxOutWitness>(encoded_witness)
            .or(Err(UnblindError::InvalidOutput))?;
        let script = self.derive_script(index).map_err(UnblindError::Scope)?;
        if script != output.script_pubkey {
            return Err(UnblindError::ScriptMismatch);
        }
        validate_proof_bounds(&output)?;
        let private_key = self
            .private_key_for(&script)
            .map_err(UnblindError::BlindingKeyDerivation)?;
        let secrets = output
            .unblind(&SECP, private_key)
            .map_err(|error| map_native_error(&error, &output))?;
        Ok(UnblindedOutput {
            asset: secrets.asset.into_inner().0,
            value: secrets.value,
            asset_blinding_factor: secrets.asset_bf.into_inner().as_ref().to_owned(),
            value_blinding_factor: secrets.value_bf.into_inner().as_ref().to_owned(),
        })
    }
}

fn validate_proof_bounds(output: &TxOut) -> Result<(), UnblindError> {
    if output.witness.rangeproof_len() > MAX_RANGEPROOF_BYTES {
        return Err(UnblindError::RangeproofTooLarge);
    }
    if output.witness.surjectionproof_len() > MAX_SURJECTION_PROOF_BYTES {
        return Err(UnblindError::SurjectionProofTooLarge);
    }
    Ok(())
}

const fn map_native_error(error: &NativeUnblindError, output: &TxOut) -> UnblindError {
    match error {
        NativeUnblindError::NotConfidential => UnblindError::NotConfidential,
        NativeUnblindError::MissingNonce => UnblindError::MissingNonce,
        NativeUnblindError::MissingRangeproof if output.witness.rangeproof.is_none() => {
            UnblindError::MissingRangeproof
        }
        NativeUnblindError::MalformedAssetId(_) => UnblindError::MalformedAsset,
        NativeUnblindError::MissingRangeproof | NativeUnblindError::Upstream(_) => {
            UnblindError::InvalidProof
        }
    }
}

#[doc = r" Exact, sanitized opening failures."]
#[non_exhaustive]
#[derive(Debug, Error, PartialEq, Eq)]
pub enum UnblindError {
    #[doc = r" Supplied bytes were not a valid consensus-encoded Elements output."]
    #[error("malformed Elements output encoding")]
    InvalidOutput,
    #[doc = r" Descriptor scope or fallible public derivation rejected the index."]
    #[error("descriptor scope or public script derivation failed")]
    Scope(#[source] DescriptorError),
    #[doc = r" Fallible SLIP-77 scalar or private-key version conversion failed."]
    #[error("SLIP-77 blinding key derivation failed")]
    BlindingKeyDerivation(#[source] DescriptorError),
    #[doc = r" The supplied output is not for the derived script."]
    #[error("output script does not match the derived descriptor script")]
    ScriptMismatch,
    #[doc = r" Output commitments were not fully confidential."]
    #[error("output is not fully confidential")]
    NotConfidential,
    #[doc = r" The output has no ECDH nonce commitment."]
    #[error("confidential output is missing its nonce")]
    MissingNonce,
    #[doc = r" The output has no value rangeproof."]
    #[error("confidential output is missing its rangeproof")]
    MissingRangeproof,
    #[doc = r" The opened asset bytes were malformed."]
    #[error("confidential output contains a malformed asset opening")]
    MalformedAsset,
    #[doc = r" Native proof rewind rejected the key, commitments, proof, or opening."]
    #[error("confidential output proof or opening is invalid")]
    InvalidProof,
    #[doc = r" Rangeproof exceeded the native proof bound."]
    #[error("confidential output rangeproof exceeds the byte limit")]
    RangeproofTooLarge,
    #[doc = r" Surjection proof exceeded the native proof bound."]
    #[error("confidential output surjection proof exceeds the byte limit")]
    SurjectionProofTooLarge,
}
