use thiserror::Error;

/// Every message here can be shown to the person using TALO, so each one says what happened in
/// plain words and, where there is one, what to do next.
#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    BadFile(String),
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{what} has changed since this edit was written")]
    Conflict { what: String },
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn bad(msg: impl Into<String>) -> Error {
    Error::BadFile(msg.into())
}
pub(crate) fn invalid(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}
pub(crate) fn missing(msg: impl Into<String>) -> Error {
    Error::NotFound(msg.into())
}
