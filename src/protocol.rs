pub mod http;

use std::{error::Error, fmt};

use http::{Http, ParseHttpError};

#[derive(Debug)]
pub enum Protocol<'a> {
    Http(Http<'a>),
}

#[derive(Debug)]
pub enum ParseError {
    Http(ParseHttpError),
}

impl ParseError {
    pub fn is_incomplete(&self) -> bool {
        matches!(self, Self::Http(ParseHttpError::Incomplete))
    }
}

impl From<ParseHttpError> for ParseError {
    fn from(error: ParseHttpError) -> Self {
        Self::Http(error)
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(error) => fmt::Display::fmt(error, formatter),
        }
    }
}

impl Error for ParseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Http(error) => Some(error),
        }
    }
}

impl<'a> TryFrom<&'a [u8]> for Protocol<'a> {
    type Error = ParseError;

    fn try_from(input: &'a [u8]) -> Result<Self, Self::Error> {
        Ok(Self::Http(Http::try_from(input)?))
    }
}
