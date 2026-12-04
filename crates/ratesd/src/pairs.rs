#![doc = r" Hourly rates for a currency pair derived from the stored sources."]
use clams_rates::{CurrencyPair, Granularity, ModelError, Rate, Source, UtcHour};
use rust_decimal::Decimal;

use crate::{
    cross::{cross, fx_spec},
    sources::Sources,
};

#[doc = "Why rates for a pair could not be derived."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum PairError {
    #[doc = "The server does not serve the pair."]
    #[error("unsupported pair")]
    Unsupported,
    #[doc = "A cross rate overflowed or divided by zero."]
    #[error("cross-rate arithmetic failed")]
    Arithmetic,
    #[doc = "A derived rate was rejected by the rate model."]
    #[error(transparent)]
    Model(#[from] ModelError),
}

struct Leg {
    at: UtcHour,
    price: Decimal,
    granularity: Granularity,
    source: Source,
}

impl Leg {
    fn into_rate(self) -> Result<Rate, ModelError> {
        Rate::new(self.at, self.price, self.granularity, self.source)
    }
}

#[doc = "Rates for `pair` with `from <= hour <= to`, ascending, each labelled by the hour at whose"]
#[doc = "end it was observed."]
#[doc = ""]
#[doc = "BTC-USD is the Bitstamp USD hourly close, preceded by `CoinCodex` daily closes for hours"]
#[doc = "before Bitstamp history begins. Every other fiat is the BTC-USD price of that hour crossed"]
#[doc = "with the latest FRED daily rate known at that hour. Hours without a"]
#[doc = "BTC-USD value or without any earlier FRED rate produce no rate."]
pub(crate) fn rates_between(
    sources: &Sources,
    pair: &CurrencyPair,
    from: UtcHour,
    to: UtcHour,
) -> Result<Vec<Rate>, PairError> {
    let quote = pair.quote().as_str();
    let usd = usd_legs(sources, from, to);
    if quote == "USD" {
        return Ok(usd
            .into_iter()
            .map(Leg::into_rate)
            .collect::<Result<_, _>>()?);
    }
    let spec = fx_spec(quote).ok_or(PairError::Unsupported)?;
    let mut rates = Vec::new();
    if let Some(fx) = sources.fx(quote) {
        for leg in usd {
            let Some(rate) = fx.at_or_before(leg.at) else {
                continue;
            };
            let price = cross(leg.price, rate, spec.quoting).ok_or(PairError::Arithmetic)?;
            rates.push(
                Leg {
                    price,
                    source: leg.source.crossed().map_err(ModelError::from)?,
                    ..leg
                }
                .into_rate()?,
            );
        }
    }
    Ok(rates)
}

fn usd_legs(sources: &Sources, from: UtcHour, to: UtcHour) -> Vec<Leg> {
    let bitstamp = sources.bitstamp();
    let bitstamp_start = bitstamp.first_at();
    let prehistory = sources
        .coincodex()
        .between(from, to)
        .iter()
        .filter(|(at, _)| bitstamp_start.is_none_or(|start| *at < start))
        .map(|(at, price)| Leg {
            at: *at,
            price: *price,
            granularity: Granularity::Day,
            source: Source::COINCODEX,
        });
    let hourly = bitstamp.between(from, to).iter().map(|(at, price)| Leg {
        at: *at,
        price: *price,
        granularity: Granularity::Hour,
        source: Source::BITSTAMP,
    });
    prehistory.chain(hourly).collect()
}
