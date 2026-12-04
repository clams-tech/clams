#![doc = r" CLN rune decoding error type."]
use super::ClnAuthorityError;

#[doc = r" Closed, credential-free rune validation failures."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClnRuneError {
    #[doc = r" Encoded rune exceeded its bound."]
    #[error("Core Lightning rune exceeds its byte limit")]
    TooLarge,
    #[doc = r" Outer URL-safe base64 was invalid or non-canonical."]
    #[error("Core Lightning rune has invalid encoding")]
    InvalidEncoding,
    #[doc = r" Decoded restrictions were malformed or outside their resource bounds."]
    #[error("Core Lightning rune restrictions are malformed")]
    MalformedRestrictions,
    #[doc = r" Current CLN numeric identifier was absent or unsupported."]
    #[error("Core Lightning rune has no supported numeric identifier")]
    InvalidUniqueId,
    #[doc = r" The method authority is not read-only or does not allow every required method."]
    #[error(transparent)]
    Authority(#[from] ClnAuthorityError),
}

impl From<base64::DecodeError> for ClnRuneError {
    fn from(error: base64::DecodeError) -> Self {
        match error {
            base64::DecodeError::InvalidByte(..)
            | base64::DecodeError::InvalidLength(_)
            | base64::DecodeError::InvalidLastSymbol(..)
            | base64::DecodeError::InvalidPadding => Self::InvalidEncoding,
        }
    }
}

impl From<runeauth::RuneError> for ClnRuneError {
    fn from(error: runeauth::RuneError) -> Self {
        match error {
            runeauth::RuneError::Unknown(_)
            | runeauth::RuneError::InvalidCondition(_)
            | runeauth::RuneError::InvalidField(_)
            | runeauth::RuneError::ValueError(_)
            | runeauth::RuneError::NoOperator(_)
            | runeauth::RuneError::Unauthorized
            | runeauth::RuneError::LessRestrictions
            | runeauth::RuneError::DoesNotMatch
            | runeauth::RuneError::Conversion(_) => Self::MalformedRestrictions,
        }
    }
}
