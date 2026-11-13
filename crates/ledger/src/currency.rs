#![doc = "Defines the lexical currency-code contract shared by fiat assets and exchange rates."]

#[doc = "Whether a code is exactly three uppercase ASCII letters other than BTC."]
#[must_use]
pub fn is_fiat_currency_code(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase()) && value != "BTC"
}
