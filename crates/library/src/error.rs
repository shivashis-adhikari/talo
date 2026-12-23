use serde::Serialize;
use talo_engine::Error as Engine;

/// Something that could not be done. `message` is shown to people as it is, so it says what
/// happened and what to do about it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fail {
    pub code: &'static str,
    pub message: String,
}

pub type Result<T> = std::result::Result<T, Fail>;

impl Fail {
    pub fn new(code: &'static str, message: impl Into<String>) -> Fail {
        Fail { code, message: message.into() }
    }
    pub fn invalid(m: impl Into<String>) -> Fail {
        Fail::new("invalid", m)
    }
    pub fn missing(m: impl Into<String>) -> Fail {
        Fail::new("missing", m)
    }
    pub fn conflict(m: impl Into<String>) -> Fail {
        Fail::new("conflict", m)
    }
}

/// Something went wrong inside TALO rather than with what was asked. The details go to the log.
fn internal(e: impl std::fmt::Display) -> Fail {
    tracing::error!("{e}");
    Fail::new(
        "internal",
        "Something went wrong inside TALO and your last change was not saved. Try again. If it keeps happening, check that this computer has free disk space.",
    )
}

impl From<Engine> for Fail {
    fn from(e: Engine) -> Fail {
        let code = match &e {
            Engine::BadFile(_) | Engine::Unsupported(_) => "unsupported",
            Engine::NotFound(_) => "missing",
            Engine::Conflict { .. } => "conflict",
            Engine::Invalid(_) => "invalid",
        };
        let mut message = e.to_string();
        if !message.ends_with(['.', '?', '!']) {
            message.push('.');
        }
        Fail::new(code, message)
    }
}
impl From<rusqlite::Error> for Fail {
    fn from(e: rusqlite::Error) -> Fail {
        internal(format!("database: {e}"))
    }
}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        internal(format!("storage: {e}"))
    }
}
impl From<serde_json::Error> for Fail {
    fn from(e: serde_json::Error) -> Fail {
        internal(format!("stored data: {e}"))
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Fail {}
