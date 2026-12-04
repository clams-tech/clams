#![doc = r" Stable rejection labels for unsupported or malformed Liquid descriptors."]
use elements_miniscript::Error as NativeError;

#[doc = r" Sanitized category of a native descriptor rejection."]
#[doc = r""]
#[doc = r" Native errors can quote the supplied descriptor, which may contain private"]
#[doc = r" material, so only this category crosses the crate boundary."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DescriptorRejection {
    #[doc = r" Malformed text, checksum, nesting, or size."]
    Syntax,
    #[doc = r" A key expression or key encoding was rejected."]
    Key,
    #[doc = r" A script fragment or script family was rejected."]
    Script,
    #[doc = r" The descriptor failed a safety, policy, or satisfiability check."]
    Safety,
}

impl DescriptorRejection {
    #[doc = r" Displayable name that never contains supplied material."]
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Syntax => "syntax",
            Self::Key => "key",
            Self::Script => "script",
            Self::Safety => "safety",
        }
    }
}

impl From<&NativeError> for DescriptorRejection {
    fn from(error: &NativeError) -> Self {
        match error {
            NativeError::ExpectedChar(_)
            | NativeError::UnexpectedStart
            | NativeError::Unexpected(_)
            | NativeError::MultiColon(_)
            | NativeError::MultiAt(_)
            | NativeError::AtOutsideOr(_)
            | NativeError::LikelyFalse
            | NativeError::UnknownWrapper(_)
            | NativeError::NonTopLevel(_)
            | NativeError::Trailing(_)
            | NativeError::BadDescriptor(_)
            | NativeError::MaxRecursiveDepthExceeded
            | NativeError::ScriptSizeTooLarge
            | NativeError::MultipathDescLenMismatch => Self::Syntax,
            NativeError::BadPubkey(_)
            | NativeError::BadPubkeySlice(_)
            | NativeError::MissingSig(_)
            | NativeError::Secp(_)
            | NativeError::PubKeyCtxError(..)
            | NativeError::AddrError(_) => Self::Key,
            NativeError::InvalidOpcode(_)
            | NativeError::NonMinimalVerify(_)
            | NativeError::InvalidPush(_)
            | NativeError::Script(_)
            | NativeError::CmsTooManyKeys(_)
            | NativeError::MultiATooManyKeys(_)
            | NativeError::TypeCheck(_)
            | NativeError::NonStandardBareScript
            | NativeError::TrNoScriptCode
            | NativeError::TrNoExplicitScript
            | NativeError::TaprootSpendInfoUnavialable
            | NativeError::BareDescriptorAddr
            | NativeError::CovError(_)
            | NativeError::BtcError(_) => Self::Script,
            NativeError::ContextError(_)
            | NativeError::AnalysisError(_)
            | NativeError::ImpossibleSatisfaction
            | NativeError::PolicyError(_)
            | NativeError::LiftError(_)
            | NativeError::CouldNotSatisfy
            | NativeError::MissingHash(_)
            | NativeError::RelativeLocktimeNotMet(_)
            | NativeError::AbsoluteLocktimeNotMet(_) => Self::Safety,
        }
    }
}
