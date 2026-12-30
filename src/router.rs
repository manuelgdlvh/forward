use std::{cmp::Reverse, net::SocketAddr};

use crate::{protocol::Protocol, rule};

pub struct Router<'a> {
    sets: Box<[rule::Set<'a>]>,
}

impl<'a> Router<'a> {
    pub fn new(mut sets: Vec<rule::Set<'a>>) -> Self {
        sets.sort_by_key(|set| Reverse(set.priority()));
        Self {
            sets: sets.into_boxed_slice(),
        }
    }

    pub fn resolve(&self, protocol: &Protocol<'_>) -> Option<SocketAddr> {
        self.sets
            .iter()
            .find(|set| set.accept(protocol))
            .map(|set| set.target())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rule::{Rule, Set, hostname};

    #[test]
    fn resolves_the_first_matching_set() {
        let preferred = "127.0.0.1:8000".parse().unwrap();
        let other = "127.0.0.1:8001".parse().unwrap();
        let router = Router::new(vec![
            Set::new(
                other,
                vec![Rule::Hostname(hostname::Rule::Equals("other.example"))],
            ),
            Set::new(
                preferred,
                vec![Rule::Hostname(hostname::Rule::Equals("api.example"))],
            ),
            Set::new(
                other,
                vec![Rule::Hostname(hostname::Rule::Contains(".example"))],
            ),
        ]);

        let request =
            Protocol::try_from(b"GET / HTTP/1.1\r\nHost: api.example\r\n\r\n".as_slice()).unwrap();
        assert_eq!(router.resolve(&request), Some(preferred));

        let request =
            Protocol::try_from(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n".as_slice()).unwrap();
        assert_eq!(router.resolve(&request), None);
    }
}
