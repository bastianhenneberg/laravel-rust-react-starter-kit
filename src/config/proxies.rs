use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use ipnet::IpNet;
use laravel::config::Section;

/// The reverse proxies this installation sits behind.
///
/// Only they may say in `X-Forwarded-For` who the client is; from anyone else those headers are dropped, so no client
/// picks its own address to slip past the limits keyed on it.
#[derive(Debug, Clone, Section)]
pub struct Proxies {
    /// `TRUSTED_PROXIES`: addresses or networks, comma-separated, or `*` for whichever proxy calls the app. A value
    /// that is neither refuses to start the app; an empty one means loopback, as when it's unset.
    #[env("TRUSTED_PROXIES", default = TrustedProxies::loopback())]
    pub trusted: TrustedProxies,

    /// `TRUST_FORWARDED_HOST`: whether those proxies also say in `X-Forwarded-Host` which host the visitor called. Off
    /// for a proxy that hands on that header as the visitor sent it, or they would choose the host in the app's
    /// addresses.
    #[env("TRUST_FORWARDED_HOST", default = true)]
    pub name_the_host: bool,
}

/// Each entry already checked, so handing the list to the framework can't fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedProxies(Vec<String>);

impl TrustedProxies {
    /// A proxy on the same machine, such as nginx in front of the binary.
    pub fn loopback() -> Self {
        Self(vec!["127.0.0.1".to_owned(), "::1".to_owned()])
    }

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

impl FromStr for TrustedProxies {
    type Err = NotAProxy;

    fn from_str(list: &str) -> Result<Self, Self::Err> {
        let proxies: Vec<String> = list
            .split(',')
            .map(str::trim)
            .filter(|proxy| !proxy.is_empty())
            .map(|proxy| {
                let is_proxy = proxy == "*" || proxy.parse::<IpNet>().is_ok() || proxy.parse::<IpAddr>().is_ok();

                if is_proxy {
                    Ok(proxy.to_owned())
                } else {
                    Err(NotAProxy(proxy.to_owned()))
                }
            })
            .collect::<Result<_, _>>()?;

        // Trusting no proxy would leave every visitor behind nginx with nginx's address, sharing one budget per IP.
        Ok(if proxies.is_empty() {
            Self::loopback()
        } else {
            Self(proxies)
        })
    }
}

#[derive(Debug)]
pub struct NotAProxy(String);

impl fmt::Display for NotAProxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is no IP address, network such as 10.0.0.0/8, or `*`", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_networks_and_any_proxy_are_read() {
        let proxies: TrustedProxies = "10.0.0.5, 172.23.0.0/16,fd00::/8 ,*".parse().unwrap();

        assert_eq!(proxies.as_slice(), ["10.0.0.5", "172.23.0.0/16", "fd00::/8", "*"]);
    }

    #[test]
    fn an_empty_list_means_loopback() {
        for empty in ["", " ", ","] {
            assert_eq!(empty.parse::<TrustedProxies>().unwrap(), TrustedProxies::loopback());
        }
    }

    #[test]
    fn a_typo_is_refused_with_its_entry() {
        let error = "127.0.0.1,172.16.0.0/33".parse::<TrustedProxies>().unwrap_err();

        assert!(
            error.to_string().starts_with("`172.16.0.0/33` is no IP address"),
            "{error}"
        );
    }
}
