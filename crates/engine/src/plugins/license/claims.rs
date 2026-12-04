#![doc = r" Parses unverified `clams-license v1` claim fields for human and JSON status display; plugins still own cryptographic signature verification."]

#[doc = r" Parsed claim fields from a `clams-license v1` message (unverified, for display only)."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseClaims {
    #[doc = r" Plugin id named in `plugin=`."]
    pub plugin: Option<String>,
    #[doc = r" Account identifier named in `account=`."]
    pub account: Option<String>,
    #[doc = r" Publisher license id named in `license=`."]
    pub license_id: Option<String>,
    #[doc = r" Licensed tax year from `tax_year=`."]
    pub tax_year: Option<i32>,
    #[doc = r" Inclusive start Unix timestamp (seconds) from `not_before=`."]
    pub not_before: Option<i64>,
    #[doc = r" Exclusive end Unix timestamp (seconds) from `not_after=`."]
    pub not_after: Option<i64>,
}

#[doc = r" Display-only validity classification of a stored license's unverified claims at `now`."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LicenseValidity {
    #[doc = r" Claim window covers `now` (`not_before <= now < not_after`)."]
    Active,
    #[doc = r" Claim window ended (`now >= not_after`)."]
    Expired,
    #[doc = r" Claim window has not started yet (`now < not_before`)."]
    NotYetValid,
    #[doc = r" Tax-year license (valid for that tax year, no time window)."]
    TaxYear(i32),
    #[doc = r" Claim text did not match the `clams-license v1` format or lacked window/year fields."]
    Unparsed,
}

impl LicenseValidity {
    #[doc = r" Stable lowercase status name for CLI text and JSON."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Expired => "expired",
            Self::NotYetValid => "not_yet_valid",
            Self::TaxYear(_) => "tax_year",
            Self::Unparsed => "unparsed",
        }
    }
}

fn parse_i32(text: &str) -> Option<i32> {
    let Ok(value) = text.parse::<i32>() else {
        return None;
    };
    Some(value)
}

fn parse_i64(text: &str) -> Option<i64> {
    let Ok(value) = text.parse::<i64>() else {
        return None;
    };
    Some(value)
}

#[doc = r" Parses a `clams-license v1` claim line for display without verifying its signature."]
#[must_use]
pub fn parse_license_claims(message: &[u8]) -> Option<LicenseClaims> {
    let Ok(text) = std::str::from_utf8(message) else {
        return None;
    };
    let trimmed = text.trim_end_matches(['\r', '\n']);
    let rest = trimmed.strip_prefix("clams-license v1 ")?;
    let mut claims = LicenseClaims {
        plugin: None,
        account: None,
        license_id: None,
        tax_year: None,
        not_before: None,
        not_after: None,
    };
    for token in rest.split(' ') {
        if token.is_empty() {
            continue;
        }
        let (key, value) = token.split_once('=')?;
        if value.is_empty() {
            return None;
        }
        match key {
            "plugin" => claims.plugin = Some(value.to_owned()),
            "account" => claims.account = Some(value.to_owned()),
            "license" => claims.license_id = Some(value.to_owned()),
            "tax_year" => claims.tax_year = parse_i32(value),
            "not_before" => claims.not_before = parse_i64(value),
            "not_after" => claims.not_after = parse_i64(value),
            _ => {}
        }
    }
    Some(claims)
}

impl LicenseClaims {
    #[doc = r" Classifies these unverified claims against Unix timestamp `now` (seconds)."]
    #[must_use]
    pub const fn validity(&self, now: i64) -> LicenseValidity {
        if let Some(year) = self.tax_year {
            return LicenseValidity::TaxYear(year);
        }
        match (self.not_before, self.not_after) {
            (Some(start), Some(_)) if now < start => LicenseValidity::NotYetValid,
            (Some(_), Some(end)) if now >= end => LicenseValidity::Expired,
            (Some(_), Some(_)) => LicenseValidity::Active,
            _ => LicenseValidity::Unparsed,
        }
    }
}
