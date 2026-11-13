#![doc = r" Per-client token bucket rate limiter."]
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr},
    num::{NonZeroU32, NonZeroUsize},
};

const UNITS_PER_TOKEN: u64 = 60_000;
const MS_PER_SECOND: u64 = 1000;
const IPV6_NETWORK_MASK: u128 = !0_u128 << 64;

#[doc = "The identity a token bucket is kept for: an IPv4 address or an IPv6 /64 network."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ClientKey(IpAddr);

impl ClientKey {
    #[doc = "Group an address: IPv4-mapped IPv6 addresses count as IPv4 and other IPv6 addresses"]
    #[doc = "share a bucket with the rest of their /64, which one subscriber can cycle through freely."]
    pub(crate) fn new(address: IpAddr) -> Self {
        Self(match address {
            IpAddr::V4(_) => address,
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or_else(
                || IpAddr::V6(Ipv6Addr::from(u128::from(v6) & IPV6_NETWORK_MASK)),
                IpAddr::V4,
            ),
        })
    }
}

#[doc = "The verdict for one request."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Admission {
    #[doc = "Serve the request."]
    Allowed,
    #[doc = "Refuse the request; the bucket holds enough tokens again after this many seconds."]
    Limited {
        #[doc = "Whole seconds, at least one."]
        retry_after_secs: u64,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Bucket {
    units: u64,
    at_ms: u64,
}

#[doc = "Per-client token buckets with a bounded table, driven by an injected millisecond clock."]
#[doc = ""]
#[doc = "A bucket holds up to `burst` tokens and refills `per_minute` tokens each minute. Time is"]
#[doc = "counted in exact integer units of 1/60000 token, so refill never rounds. The table never"]
#[doc = "holds more than `capacity` clients: when full, buckets that have refilled completely are"]
#[doc = "dropped (they equal a fresh bucket), and if none qualify the least recently seen goes."]
#[derive(Debug)]
pub(crate) struct RateLimiter {
    burst_units: u64,
    refill_units_per_ms: u64,
    capacity: usize,
    pub(crate) buckets: HashMap<ClientKey, Bucket>,
}

impl RateLimiter {
    #[doc = "A limiter with the given burst, refill rate, and table bound."]
    pub(crate) fn new(burst: NonZeroU32, per_minute: NonZeroU32, capacity: NonZeroUsize) -> Self {
        Self {
            burst_units: u64::from(burst.get()) * UNITS_PER_TOKEN,
            refill_units_per_ms: u64::from(per_minute.get()),
            capacity: capacity.get(),
            buckets: HashMap::new(),
        }
    }

    #[doc = "Charge `cost` tokens to `client` at `now_ms`, a monotonic millisecond reading."]
    pub(crate) fn admit(&mut self, client: ClientKey, cost: u32, now_ms: u64) -> Admission {
        if !self.buckets.contains_key(&client) {
            self.make_room(now_ms);
        }
        let burst_units = self.burst_units;
        let refill = self.refill_units_per_ms;
        let bucket = self.buckets.entry(client).or_insert(Bucket {
            units: burst_units,
            at_ms: now_ms,
        });
        let elapsed = now_ms.saturating_sub(bucket.at_ms);
        bucket.units = bucket
            .units
            .saturating_add(elapsed.saturating_mul(refill))
            .min(burst_units);
        bucket.at_ms = now_ms;
        let price = u64::from(cost)
            .saturating_mul(UNITS_PER_TOKEN)
            .min(burst_units);
        match bucket.units.checked_sub(price) {
            Some(left) => {
                bucket.units = left;
                Admission::Allowed
            }
            None => Admission::Limited {
                retry_after_secs: price
                    .saturating_sub(bucket.units)
                    .div_ceil(refill.saturating_mul(MS_PER_SECOND))
                    .max(1),
            },
        }
    }

    fn make_room(&mut self, now_ms: u64) {
        if self.buckets.len() < self.capacity {
            return;
        }
        let (burst_units, refill) = (self.burst_units, self.refill_units_per_ms);
        self.buckets.retain(|_, bucket| {
            let elapsed = now_ms.saturating_sub(bucket.at_ms);
            bucket.units.saturating_add(elapsed.saturating_mul(refill)) < burst_units
        });
        if self.buckets.len() < self.capacity {
            return;
        }
        let oldest = self
            .buckets
            .iter()
            .min_by_key(|(_, bucket)| bucket.at_ms)
            .map(|(client, _)| *client);
        if let Some(client) = oldest {
            self.buckets.remove(&client);
        }
    }
}
