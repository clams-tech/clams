#![doc = r" `SOCKS5h` proxy URL validation shared across HTTP clients."]

use url::Url;

use crate::{Error, root::is_onion};

pub(crate) fn build_socks5h_proxy(proxy: url::Url) -> Result<reqwest::Proxy, Error> {
    validate_socks5h_url(&proxy)?;
    reqwest::Proxy::all(proxy).map_err(Error::client_build)
}

pub(crate) fn parse_socks5h_proxy(input: &str) -> Result<reqwest::Proxy, Error> {
    let url = Url::parse(input).map_err(Error::Url)?;
    build_socks5h_proxy(url)
}

fn validate_socks5h_url(proxy: &Url) -> Result<(), Error> {
    let valid_host = proxy.host_str().is_some_and(|host| !is_onion(host));
    let valid_port = proxy.port().is_some_and(|port| port != 0);
    let clean_authority = proxy.username().is_empty()
        && proxy.password().is_none()
        && matches!(proxy.path(), "" | "/")
        && proxy.query().is_none()
        && proxy.fragment().is_none();
    if proxy.scheme() != "socks5h" || !valid_host || !valid_port || !clean_authority {
        return Err(Error::InvalidProxy);
    }
    Ok(())
}

