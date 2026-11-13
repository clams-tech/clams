#![doc = "Canonicalization of host endpoints and loopback detection."]
use crate::Cause;
use std::net::{IpAddr, Ipv6Addr};
use url::Url;

#[doc = r" Parses a credential-free `scheme://host:port` endpoint with an explicit port and no path."]
#[doc = r""]
#[doc = r" `canonical_scheme` maps a URL scheme, hostname and whether it is a literal loopback IP to"]
#[doc = r" the stored scheme, or `None` when the combination is unsupported. Hosts are lowercased"]
#[doc = r" unless they are loopback IP literals, and both input and canonical forms are bounded."]
pub(crate) fn canonical_host_endpoint(
    value: &str,
    max_bytes: usize,
    canonical_scheme: fn(&str, &str, bool) -> Option<&'static str>,
) -> Result<String, Cause> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > max_bytes {
        return Err(Cause::Rejected);
    }
    let url = Url::parse(trimmed)?;
    let host = url.host_str().ok_or(Cause::Rejected)?;
    let address_text = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    let loopback = is_loopback_literal(host)?;
    let scheme = canonical_scheme(url.scheme(), host, loopback).ok_or(Cause::Rejected)?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
    {
        return Err(Cause::Rejected);
    }
    let port = names_port(trimmed)
        .then(|| url.port_or_known_default())
        .flatten()
        .ok_or(Cause::Rejected)?;
    let host = if loopback {
        address_text.to_owned()
    } else {
        address_text.to_ascii_lowercase()
    };
    let canonical = if host.parse::<Ipv6Addr>().is_ok() {
        format!("{scheme}://[{host}]:{port}")
    } else {
        format!("{scheme}://{host}:{port}")
    };
    if canonical.len() > max_bytes {
        return Err(Cause::Rejected);
    }
    Ok(canonical)
}

#[doc = r" Whether the URL text writes a nonempty port after its host, including the scheme's default"]
#[doc = r" port, which `Url::port` reports as absent."]
fn names_port(text: &str) -> bool {
    let authority = text
        .split_once("://")
        .map_or(text, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    let after_host = authority
        .rsplit_once(']')
        .map_or(authority, |(_, rest)| rest);
    after_host
        .rsplit_once(':')
        .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
}

#[doc = r" Whether a URL host is a literal loopback IP address; domain names never qualify, and a"]
#[doc = r" host which is shaped like an IP address but does not parse as one is rejected."]
pub(crate) fn is_loopback_literal(host: &str) -> Result<bool, Cause> {
    let address_text = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    let ip_shaped = address_text.contains(':')
        || address_text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.');
    if !ip_shaped {
        return Ok(false);
    }
    Ok(address_text.parse::<IpAddr>()?.is_loopback())
}
