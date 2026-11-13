#![doc = r" Supported FX quotes and cross-rate arithmetic against USD."]
use rust_decimal::Decimal;

const CROSS_SCALE: u32 = 6;

#[doc = "How a FRED series quotes its currency against the US dollar."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Quoting {
    #[doc = "Units of the foreign currency per US dollar (for example `DEXJPUS`): multiply."]
    ForeignPerUsd,
    #[doc = "US dollars per unit of the foreign currency (for example `DEXUSEU`): divide."]
    UsdPerForeign,
}

#[doc = "One FRED daily series used to synthesize BTC against a fiat currency."]
#[derive(Clone, Copy, Debug)]
pub(crate) struct FxSpec {
    pub quote: &'static str,
    pub series_id: &'static str,
    pub quoting: Quoting,
}

const fn spec(quote: &'static str, series_id: &'static str, quoting: Quoting) -> FxSpec {
    FxSpec {
        quote,
        series_id,
        quoting,
    }
}

#[doc = "Every fiat the server crosses through FRED, in serving order."]
pub(crate) const FX_SPECS: [FxSpec; 18] = [
    spec("EUR", "DEXUSEU", Quoting::UsdPerForeign),
    spec("JPY", "DEXJPUS", Quoting::ForeignPerUsd),
    spec("GBP", "DEXUSUK", Quoting::UsdPerForeign),
    spec("CNY", "DEXCHUS", Quoting::ForeignPerUsd),
    spec("AUD", "DEXUSAL", Quoting::UsdPerForeign),
    spec("CAD", "DEXCAUS", Quoting::ForeignPerUsd),
    spec("CHF", "DEXSZUS", Quoting::ForeignPerUsd),
    spec("HKD", "DEXHKUS", Quoting::ForeignPerUsd),
    spec("NZD", "DEXUSNZ", Quoting::UsdPerForeign),
    spec("SEK", "DEXSDUS", Quoting::ForeignPerUsd),
    spec("KRW", "DEXKOUS", Quoting::ForeignPerUsd),
    spec("SGD", "DEXSIUS", Quoting::ForeignPerUsd),
    spec("MXN", "DEXMXUS", Quoting::ForeignPerUsd),
    spec("INR", "DEXINUS", Quoting::ForeignPerUsd),
    spec("BRL", "DEXBZUS", Quoting::ForeignPerUsd),
    spec("NOK", "DEXNOUS", Quoting::ForeignPerUsd),
    spec("ZAR", "DEXSFUS", Quoting::ForeignPerUsd),
    spec("DKK", "DEXDNUS", Quoting::ForeignPerUsd),
];

#[doc = "The FRED series for a quote currency, if the server crosses it."]
pub(crate) fn fx_spec(quote: &str) -> Option<&'static FxSpec> {
    FX_SPECS.iter().find(|spec| spec.quote == quote)
}

#[doc = "Whether the server serves BTC against `quote`: US dollars or any crossed fiat."]
pub(crate) fn is_supported(quote: &str) -> bool {
    quote == "USD" || fx_spec(quote).is_some()
}

#[doc = "Convert a BTC-USD price into another fiat with one daily FRED rate."]
#[doc = ""]
#[doc = "The result is rounded half to even to six decimals once, after the multiplication or"]
#[doc = "division. Returns `None` on overflow or division by zero."]
pub(crate) fn cross(btc_usd: Decimal, fx: Decimal, quoting: Quoting) -> Option<Decimal> {
    let price = match quoting {
        Quoting::ForeignPerUsd => btc_usd.checked_mul(fx)?,
        Quoting::UsdPerForeign => btc_usd.checked_div(fx)?,
    };
    Some(price.round_dp(CROSS_SCALE))
}
