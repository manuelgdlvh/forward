pub mod hostname;

use std::net::SocketAddr;

use serde::Deserialize;

use crate::protocol::Protocol;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Config {
    Hostname(hostname::Config),
}

pub enum Rule<'a> {
    Hostname(hostname::Rule<'a>),
}

impl<'a> From<&'a Config> for Rule<'a> {
    fn from(config: &'a Config) -> Self {
        match config {
            Config::Hostname(hostname) => Self::Hostname(hostname.into()),
        }
    }
}

impl Rule<'_> {
    pub fn accept(&self, protocol: &Protocol<'_>) -> bool {
        match self {
            Self::Hostname(rule) => rule.accept(protocol),
        }
    }

    pub fn priority(&self) -> u32 {
        match self {
            Self::Hostname(_) => 0,
        }
    }
}

pub struct Set<'a> {
    target: SocketAddr,
    rules: Box<[Rule<'a>]>,
    priority: u64,
}

impl<'a> Set<'a> {
    pub fn new(target: SocketAddr, rules: Vec<Rule<'a>>) -> Self {
        let priority = rules.iter().map(|rule| u64::from(rule.priority())).sum();
        Self {
            target,
            rules: rules.into_boxed_slice(),
            priority,
        }
    }

    pub fn priority(&self) -> u64 {
        self.priority
    }

    pub fn target(&self) -> SocketAddr {
        self.target
    }

    pub fn accept(&self, protocol: &Protocol<'_>) -> bool {
        self.rules.iter().all(|rule| rule.accept(protocol))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostname_rules_match_the_host_header_without_its_port() {
        let input = b"GET / HTTP/1.1\r\nhOsT: Api.Example.COM:8080\r\n\r\n";
        let request = Protocol::try_from(input.as_slice()).unwrap();
        let pattern = String::from("api.example.com");
        assert!(Rule::Hostname(hostname::Rule::Equals(&pattern)).accept(&request));
        assert!(Rule::Hostname(hostname::Rule::Contains("EXAMPLE")).accept(&request));
        assert!(!Rule::Hostname(hostname::Rule::Contains("8080")).accept(&request));

        let input = b"GET / HTTP/1.0\r\n\r\n";
        let request = Protocol::try_from(input.as_slice()).unwrap();
        assert!(!Rule::Hostname(hostname::Rule::Contains("")).accept(&request));
    }
}
