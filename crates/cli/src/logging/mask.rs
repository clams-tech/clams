#![doc = r" Keyed-hash masking that replaces a private value with its kind and a short stable tag."]

use super::typed::TypedValues;
use bitcoin::hashes::{Hash as _, HashEngine as _, hmac, sha256};

#[doc = r" Bytes of the per-machine masking key."]
pub(super) const KEY_BYTES: usize = 32;

#[doc = r" What a masked value was, printed before its tag so a reader knows the value's role."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Address,
    Txid,
    Xpub,
    Descriptor,
    Script,
    PaymentHash,
    Invoice,
    Pubkey,
    Channel,
    Hex,
    Identifier,
    Amount,
    Host,
    Label,
    Path,
}

impl Kind {
    pub(super) const fn prefix(self) -> &'static str {
        match self {
            Self::Address => "addr",
            Self::Txid => "txid",
            Self::Xpub => "xpub",
            Self::Descriptor => "desc",
            Self::Script => "script",
            Self::PaymentHash => "phash",
            Self::Invoice => "invoice",
            Self::Pubkey => "pk",
            Self::Channel => "chan",
            Self::Hex => "hex",
            Self::Identifier => "id",
            Self::Amount => "amt",
            Self::Host => "host",
            Self::Label => "label",
            Self::Path => "path",
        }
    }
}

#[doc = r" Masks values with an HMAC-SHA256 under the machine's private log key."]
#[doc = r""]
#[doc = r" The same value and kind always produce the same tag on one machine, so lines correlate,"]
#[doc = r" while a reader without the key cannot test a guessed address or txid against a tag."]
pub(crate) struct Masker {
    key: [u8; KEY_BYTES],
    typed: TypedValues,
}

impl Masker {
    pub(super) const fn new(key: [u8; KEY_BYTES], typed: TypedValues) -> Self {
        Self { key, typed }
    }

    #[doc = r" Masks the values typed on this command's line wherever they occur in `text`."]
    pub(super) fn mask_typed(&self, text: &str) -> String {
        self.typed.mask(text, self)
    }

    #[doc = r" Returns `kind:tag` for `value`, the tag being the first 4 digest bytes in hex: short,"]
    #[doc = r" while two distinct values in one support log practically never share a tag."]
    pub(super) fn mask(&self, kind: Kind, value: &str) -> String {
        let mut engine = hmac::HmacEngine::<sha256::Hash>::new(&self.key);
        engine.input(kind.prefix().as_bytes());
        engine.input(&[0]);
        engine.input(value.as_bytes());
        let digest = hmac::Hmac::<sha256::Hash>::from_engine(engine).to_byte_array();
        let [first, second, third, fourth, ..] = digest;
        let tag = u32::from_be_bytes([first, second, third, fourth]);
        format!("{}:{tag:08x}", kind.prefix())
    }
}
