#![doc = r" Post-DNS SSRF IP address policy for resolved HTTP endpoints."]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crate::Error;

#[doc = r" Policy governing which resolved IP addresses an HTTP fetcher may connect to."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IpPolicy {
    #[doc = r" Permit only globally routable unicast public IP addresses."]
    #[default]
    PublicOnly,
    #[doc = r" Also permit loopback, private, and link-local addresses (for local nodes or user endpoints)."]
    AllowPrivateLoopback,
}

#[doc = r" Reports whether `ip` is a globally routable unicast public IP address."]
#[must_use]
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

#[doc = r" Validate one IP address against `policy`."]
#[doc = r""]
#[doc = r"# Errors"]
#[doc = r" Returns [`Error::DisallowedAddress`] when `ip` is rejected by `policy`."]
pub fn validate_ip(ip: IpAddr, policy: IpPolicy) -> Result<(), Error> {
    if permits_ip(ip, policy) {
        Ok(())
    } else {
        Err(Error::DisallowedAddress)
    }
}

pub(crate) fn validate_resolved_addresses(
    addresses: &[SocketAddr],
    policy: IpPolicy,
) -> Result<(), Error> {
    if addresses.is_empty() {
        return Err(Error::Dns(clams_dns::Error::Lookup));
    }
    if addresses
        .iter()
        .all(|address| permits_ip(address.ip(), policy))
    {
        Ok(())
    } else {
        Err(Error::DisallowedAddress)
    }
}

fn permits_ip(ip: IpAddr, policy: IpPolicy) -> bool {
    match policy {
        IpPolicy::PublicOnly => is_public_ip(ip),
        IpPolicy::AllowPrivateLoopback => is_unicast_non_unspecified(ip),
    }
}

fn is_unicast_non_unspecified(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_unicast_non_unspecified_v4(v4),
        IpAddr::V6(v6) => is_unicast_non_unspecified_v6(v6),
    }
}

fn is_unicast_non_unspecified_v4(ip: Ipv4Addr) -> bool {
    let [first, _, _, _] = ip.octets();
    !(ip.is_unspecified() || first == 0 || ip.is_multicast() || ip.is_broadcast())
}

fn is_unicast_non_unspecified_v6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_unicast_non_unspecified_v4(mapped);
    }
    !(ip.is_unspecified() || ip.is_multicast())
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let shared_cgnat = a == 100 && (b & 0b1100_0000) == 64;
    let protocol_assignment = a == 192 && b == 0 && c == 0;
    let benchmarking = a == 198 && (b & 0b1111_1110) == 18;
    let reserved = a >= 240;
    is_unicast_non_unspecified_v4(ip)
        && !(ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_documentation()
            || shared_cgnat
            || protocol_assignment
            || benchmarking
            || reserved)
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_public_ipv4(mapped);
    }
    if let Some(embedded) = ipv4_compatible_or_6to4(ip)
        && !is_public_ipv4(embedded)
    {
        return false;
    }
    is_unicast_non_unspecified_v6(ip)
        && !(ip.is_loopback()
            || ip.is_unique_local()
            || ip.is_unicast_link_local()
            || is_special_ipv6_prefix(ip))
}

fn is_special_ipv6_prefix(ip: Ipv6Addr) -> bool {
    let [s0, s1, s2, s3, _, _, _, _] = ip.segments();
    let documentation = s0 == 0x2001 && s1 == 0x0db8;
    let benchmarking = s0 == 0x2001 && s1 == 0x0002 && s2 == 0;
    let discard = s0 == 0x0100 && s1 == 0 && s2 == 0 && s3 == 0;
    let site_local = (s0 & 0xffc0) == 0xfec0;
    documentation || benchmarking || discard || site_local
}

fn ipv4_compatible_or_6to4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let [s0, s1, s2, s3, s4, s5, s6, s7] = ip.segments();
    if s0 == 0 && s1 == 0 && s2 == 0 && s3 == 0 && s4 == 0 && s5 == 0 && (s6 != 0 || s7 > 1) {
        return Some(Ipv4Addr::from((u32::from(s6) << 16) | u32::from(s7)));
    }
    if s0 == 0x2002 {
        return Some(Ipv4Addr::from((u32::from(s1) << 16) | u32::from(s2)));
    }
    None
}

