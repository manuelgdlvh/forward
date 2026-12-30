use std::{
    error::Error,
    fs, io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::Path,
};

use serde::Deserialize;

use crate::rule;

const DEFAULT_LOCAL_PORT: u16 = 80;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    global: Global,
    #[serde(default, rename = "route")]
    sets: Vec<RuleSet>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Global {
    bind: BindAddress,
    #[serde(default)]
    mdns: Vec<String>,
}

impl Default for Global {
    fn default() -> Self {
        Self {
            bind: BindAddress::Socket(SocketAddr::from((Ipv4Addr::LOCALHOST, 8080))),
            mdns: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
enum BindAddress {
    Socket(SocketAddr),
    Local(u16),
}

impl TryFrom<String> for BindAddress {
    type Error = Box<dyn Error + Send + Sync>;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value == "local" {
            return Ok(Self::Local(DEFAULT_LOCAL_PORT));
        }
        if let Some(port) = value.strip_prefix("local:") {
            return Ok(Self::Local(port.parse()?));
        }
        Ok(Self::Socket(value.parse()?))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleSet {
    target: SocketAddr,
    rules: Vec<rule::Config>,
}

impl Config {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let contents = fs::read_to_string(path)?;
        Ok(toml::from_str(&contents)?)
    }

    /// Resolves `local` to an active LAN IPv4 address, using port 80 by default.
    pub fn bind_addr(&self) -> io::Result<SocketAddr> {
        match self.global.bind {
            BindAddress::Socket(address) => Ok(address),
            BindAddress::Local(port) => if_addrs::get_if_addrs()?
                .into_iter()
                .filter(|interface| interface.is_oper_up() && !interface.is_loopback())
                .filter_map(|interface| match interface.ip() {
                    IpAddr::V4(ip) => Some((ip, interface.is_p2p())),
                    IpAddr::V6(_) => None,
                })
                .min_by_key(|(ip, is_p2p)| (ip.is_link_local(), *is_p2p, !ip.is_private()))
                .map(|(ip, _)| SocketAddr::from((ip, port)))
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::AddrNotAvailable,
                        "no active non-loopback IPv4 address found",
                    )
                }),
        }
    }

    pub fn mdns(&self) -> &[String] {
        &self.global.mdns
    }

    /// Builds the rule sets in file order. Their patterns borrow from this config.
    pub fn sets(&self) -> Vec<rule::Set<'_>> {
        self.sets
            .iter()
            .map(|set| rule::Set::new(set.target, set.rules.iter().map(rule::Rule::from).collect()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{protocol::Protocol, router::Router};

    #[test]
    fn parses_local_and_explicit_bind_addresses() {
        let local: Config = toml::from_str("[global]\nbind = 'local'").unwrap();
        assert!(matches!(local.global.bind, BindAddress::Local(80)));

        let local: Config = toml::from_str("[global]\nbind = 'local:9090'").unwrap();
        assert!(matches!(local.global.bind, BindAddress::Local(9090)));
        assert!(toml::from_str::<Config>("[global]\nbind = 'local:65536'").is_err());

        let explicit: Config = toml::from_str("[global]\nbind = '[::1]:9090'").unwrap();
        assert_eq!(explicit.bind_addr().unwrap(), "[::1]:9090".parse().unwrap());
        assert!(explicit.mdns().is_empty());
        assert!(toml::from_str::<Config>("[global]\nbind = '127.0.0.1'").is_err());
    }

    #[test]
    fn loads_example_and_routes_overlapping_matches_in_file_order() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("forward.example.toml");
        let config = Config::load(path).unwrap();
        assert!(matches!(config.global.bind, BindAddress::Local(80)));
        assert_eq!(
            config.mdns(),
            [
                "api-forward.local",
                "staging-forward.local",
                "www-forward.local"
            ]
        );
        let router = Router::new(config.sets());

        for (host, expected_port) in [
            ("api-forward.local", Some(8000)),
            ("staging-forward.local", Some(8001)),
            ("www-forward.local", Some(8002)),
            ("staging.example.net", None),
        ] {
            let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n");
            let protocol = Protocol::try_from(request.as_bytes()).unwrap();
            assert_eq!(
                router.resolve(&protocol).map(|target| target.port()),
                expected_port
            );
        }
    }
}
