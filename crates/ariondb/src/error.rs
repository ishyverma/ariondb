use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o error: {0}")]
    Io(#[from] io::Error),
    #[error("corruption detected: {0}")]
    Corruption(String),
    #[error("wrong passphrase, or the keyring file was modified")]
    WrongKey,
    #[error("database is already open in another process or handle")]
    Locked,
    #[error("database is closed")]
    Closed,
    #[error("scope not found (it never existed, or it was forgotten)")]
    ScopeNotFound,
    #[error("not found: {0}")]
    NotFound(String),
    #[error("no principal given: reads must say who is asking")]
    PermissionRequired,
    #[error("invalid argument: {0}")]
    Invalid(String),
    #[error("embedding server: {0}")]
    Embedding(String),
    #[error("database stopped accepting work after a storage failure: {0}")]
    Poisoned(String),
}

impl Error {
    /// Stable identifier, the same in every language binding.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Io(_) => "io",
            Error::Corruption(_) => "corruption",
            Error::WrongKey => "wrong_key",
            Error::Locked => "locked",
            Error::Closed => "closed",
            Error::ScopeNotFound => "scope_not_found",
            Error::NotFound(_) => "not_found",
            Error::PermissionRequired => "permission_required",
            Error::Invalid(_) => "invalid",
            Error::Embedding(_) => "embedding",
            Error::Poisoned(_) => "poisoned",
        }
    }
}

pub(crate) fn corrupt(msg: impl Into<String>) -> Error {
    Error::Corruption(msg.into())
}
pub(crate) fn invalid(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}
