#![doc = "Recognizes a raw BOLT11 invoice or BOLT12 offer string."]

const HRPS: &[&str] = &["lnbc", "lntb", "lnbcrt", "lno1"];
const MIN_CHARS: usize = 32;

#[doc = "True when `text` is one raw Lightning invoice or offer."]
#[doc = ""]
#[doc = "Trims surrounding whitespace, then requires at least 32 characters, no"]
#[doc = "whitespace inside the token, and a mainnet, testnet, regtest, or offer prefix."]
#[must_use]
pub fn is_raw_lightning_invoice(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.contains(char::is_whitespace) || trimmed.len() < MIN_CHARS {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    HRPS.iter().any(|prefix| lower.starts_with(prefix))
}

#[doc = "AND-joined SQL terms that exclude a raw Lightning invoice from `lower_expr`."]
#[doc = ""]
#[doc = "`lower_expr` is a trusted SQL expression for the lowercased memo, not user input."]
#[doc = "The terms use the same prefixes as [`is_raw_lightning_invoice`]."]
#[must_use]
pub fn raw_lightning_invoice_sql_exclusion(lower_expr: &str) -> String {
    let mut terms = Vec::with_capacity(HRPS.len());
    for prefix in HRPS {
        terms.push(format!("{lower_expr} NOT LIKE '{prefix}%'"));
    }
    terms.join(" AND ")
}

