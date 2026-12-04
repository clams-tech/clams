#![doc = "Pure boundary for viewing a narrowly supported Liquid confidential descriptor. `Slip77Descriptor::parse` accepts one bounded `ct(slip77(...),elwpkh(...))` capability, derives public scripts and blinding keys for an explicit range and opens an exact matching confidential output by rangeproof rewind. `PublicDescriptor` validates the persisted public definition without the viewing key. The private key is never cloned, formatted or serialized. A script match does not prove ownership or classification."]

mod descriptor;
mod public;
mod unblind;

pub use descriptor::{
    BlindingPublicKey, DerivationRange, DerivedScript, DescriptorError, DescriptorRejection,
    MAX_DERIVATIONS, MAX_DESCRIPTOR_BYTES, ScriptPubkey, Slip77Descriptor,
};
pub use public::{DerivedPublicScript, PublicDescriptor};
pub use unblind::{
    MAX_RANGEPROOF_BYTES, MAX_SURJECTION_PROOF_BYTES, UnblindError, UnblindedOutput,
};
