use serde::{Serialize, Serializer};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Store(#[from] timewent_store::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid config: {}", .0.join("; "))]
    InvalidConfig(Vec<String>),
    #[error("export path must be an absolute path to a .json file: {0}")]
    ExportPath(String),
    #[error("{0}")]
    Tauri(#[from] tauri::Error),
    /// Unusable or unavailable peek key; the previous key stays registered.
    #[error("{0}")]
    Shortcut(String),
    #[error("invalid prefs: {0}")]
    InvalidPrefs(String),
    #[error("invalid range: {0}")]
    InvalidRange(String),
    /// Update / export failures the ui translates: the message is the JSON of [`Failure`].
    #[error("{}", .0.to_json())]
    Coded(Failure),
}

/// A stable code the ui translates, plus the English detail (DESIGN §11.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    Network,
    NotWritable,
    VerifyFailed,
    NoAsset,
    Folder,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Failure {
    pub code: Code,
    pub detail: String,
}

impl Failure {
    pub fn new(code: Code, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| self.detail.clone())
    }
}

/// Commands reject with the message string; the ui shows it as-is.
impl Serialize for Error {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coded_failures_reject_with_their_json() {
        let e = Error::Coded(Failure::new(
            Code::NotWritable,
            "/Applications is read-only",
        ));
        assert_eq!(
            serde_json::to_value(&e).expect("json"),
            serde_json::json!(r#"{"code":"not_writable","detail":"/Applications is read-only"}"#)
        );
        for (code, token) in [
            (Code::Network, "network"),
            (Code::VerifyFailed, "verify_failed"),
            (Code::NoAsset, "no_asset"),
            (Code::Folder, "folder"),
            (Code::Unknown, "unknown"),
        ] {
            assert_eq!(
                serde_json::to_value(code).expect("json"),
                serde_json::json!(token)
            );
        }
    }
}
