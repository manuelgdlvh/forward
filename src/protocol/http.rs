use std::{collections::HashMap, fmt, str};

const HEADER_SEPARATOR: &[u8] = b"\r\n\r\n";

#[derive(Debug)]
pub struct Http<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub version: &'a str,
    pub headers: HashMap<&'a str, &'a str>,
    pub body: &'a [u8],
}

impl<'a> Http<'a> {
    pub fn hostname(&self) -> Option<&'a str> {
        let mut hosts = self
            .headers
            .iter()
            .filter_map(|(name, value)| name.eq_ignore_ascii_case("Host").then_some(*value));
        let (Some(authority), None) = (hosts.next(), hosts.next()) else {
            return None;
        };

        let hostname = if let Some(bracketed) = authority.strip_prefix('[') {
            bracketed.split_once(']')?.0
        } else {
            authority
                .split_once(':')
                .map_or(authority, |(host, _)| host)
        };
        (!hostname.is_empty()).then_some(hostname)
    }
}

#[derive(Debug)]
pub enum ParseHttpError {
    Incomplete,
    Invalid,
}

impl fmt::Display for ParseHttpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Incomplete => "incomplete HTTP/1 request head",
            Self::Invalid => "invalid HTTP/1 request head",
        })
    }
}

impl std::error::Error for ParseHttpError {}

impl<'a> TryFrom<&'a [u8]> for Http<'a> {
    type Error = ParseHttpError;

    fn try_from(input: &'a [u8]) -> Result<Self, Self::Error> {
        let head_end = input
            .windows(HEADER_SEPARATOR.len())
            .position(|window| window == HEADER_SEPARATOR)
            .ok_or(ParseHttpError::Incomplete)?;
        let head = str::from_utf8(&input[..head_end]).map_err(|_| ParseHttpError::Invalid)?;
        let body = &input[head_end + HEADER_SEPARATOR.len()..];

        let mut lines = head.split("\r\n");
        let mut request_line = lines.next().ok_or(ParseHttpError::Invalid)?.split(' ');
        let method = request_line.next().ok_or(ParseHttpError::Invalid)?;
        let path = request_line.next().ok_or(ParseHttpError::Invalid)?;
        let version = request_line.next().ok_or(ParseHttpError::Invalid)?;
        if method.is_empty() || path.is_empty() {
            return Err(ParseHttpError::Invalid);
        }

        let mut headers = HashMap::new();
        for line in lines {
            let (name, value) = line.split_once(':').ok_or(ParseHttpError::Invalid)?;
            headers.insert(name, value.trim_matches([' ', '\t']));
        }

        Ok(Self {
            method,
            path,
            version,
            headers,
            body,
        })
    }
}
