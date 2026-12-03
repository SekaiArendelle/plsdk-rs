//! Errors returned by the blocking HTTP client.

use std::fmt;

/// A structural HTTP, API, transport, or decoding failure.
#[derive(thiserror::Error)]
pub enum Error {
    /// The server returned an HTTP status that has no more specific mapping.
    #[error("HTTP request failed with status {code}")]
    Status { code: u16 },
    /// The API returned a non-success `Status` value.
    #[error("API error {status}")]
    Api { status: i64, message: String },
    /// The server rejected the credentials or the request was made without credentials.
    #[error("unauthorized")]
    Unauthorized,
    /// The server rate limited the request.
    #[error("rate limited")]
    RateLimited { retry_after: Option<u64> },
    /// A transport failure occurred. The value is a structural diagnostic, never a body.
    #[error("HTTP transport error: {0}")]
    Transport(String),
    /// The response could not be decoded or did not match its expected structure.
    #[error("response decode failed: {0}")]
    Decode(String),
}

impl Error {
    /// Returns the server-provided message for an API error, if present.
    pub fn api_message(&self) -> Option<&str> {
        match self {
            Self::Api { message, .. } => Some(message),
            _ => None,
        }
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status { code } => formatter
                .debug_struct("Status")
                .field("code", code)
                .finish(),
            Self::Api { status, .. } => formatter
                .debug_struct("Api")
                .field("status", status)
                .finish(),
            Self::Unauthorized => formatter.write_str("Unauthorized"),
            Self::RateLimited { retry_after } => formatter
                .debug_struct("RateLimited")
                .field("retry_after", retry_after)
                .finish(),
            Self::Transport(message) => formatter.debug_tuple("Transport").field(message).finish(),
            Self::Decode(message) => formatter.debug_tuple("Decode").field(message).finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn api_message_is_accessible_but_not_formatted() {
        let message = "server echoed token-secret-value";
        let error = Error::Api {
            status: 400,
            message: message.to_owned(),
        };

        assert_eq!(error.api_message(), Some(message));
        assert_eq!(error.to_string(), "API error 400");
        assert!(!format!("{error:?}").contains(message));
    }
}
