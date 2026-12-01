use serde::Deserialize;

#[derive(Debug)]
pub enum HarnessError {
    B2 {
        status: u16,
        code: String,
        message: String,
    },
    Http(reqwest::Error),
    Io {
        path: String,
        source: std::io::Error,
    },
    MissingEnv(&'static str),
    InvalidResponse {
        what: &'static str,
    },
}

impl std::fmt::Display for HarnessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HarnessError::B2 {
                status,
                code,
                message,
            } => write!(f, "B2 error {status} ({code}): {message}"),
            HarnessError::Http(e) => write!(f, "http call failed: {e}"),
            HarnessError::Io { path, source } => write!(f, "io failed on {path}: {source}"),
            HarnessError::MissingEnv(name) => {
                write!(f, "missing env var {name} (export it, don't hardcode)")
            }
            HarnessError::InvalidResponse { what } => write!(f, "invalid response: what={what}"),
        }
    }
}

impl std::error::Error for HarnessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            HarnessError::Http(e) => Some(e),
            HarnessError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<reqwest::Error> for HarnessError {
    fn from(e: reqwest::Error) -> Self {
        HarnessError::Http(e)
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct B2ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
}
