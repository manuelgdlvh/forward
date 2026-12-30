use serde::Deserialize;

use crate::protocol::Protocol;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Config {
    Equals(String),
    Contains(String),
}

pub enum Rule<'a> {
    Equals(&'a str),
    Contains(&'a str),
}

impl<'a> From<&'a Config> for Rule<'a> {
    fn from(config: &'a Config) -> Self {
        match config {
            Config::Equals(pattern) => Self::Equals(pattern),
            Config::Contains(pattern) => Self::Contains(pattern),
        }
    }
}

impl Rule<'_> {
    pub fn accept(&self, protocol: &Protocol<'_>) -> bool {
        let hostname = match protocol {
            Protocol::Http(request) => request.hostname(),
        };
        let Some(hostname) = hostname else {
            return false;
        };

        match self {
            Self::Equals(expected) => hostname.eq_ignore_ascii_case(expected),
            Self::Contains(part) => {
                part.is_empty()
                    || hostname
                        .as_bytes()
                        .windows(part.len())
                        .any(|window| window.eq_ignore_ascii_case(part.as_bytes()))
            }
        }
    }
}
