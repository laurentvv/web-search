use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
#[derive(Deserialize, Serialize, Debug)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}
#[derive(Deserialize, Serialize)]
pub struct Search {
    pub query: String,
    pub provider: String,
    pub cached: bool,
    pub results: Vec<SearchResult>,
}
#[derive(Serialize)]
pub struct Read {
    pub url: String,
    pub title: String,
    pub cached: bool,
    pub truncated: bool,
    pub markdown: String,
}
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid request: {0}")]
    Invalid(&'static str),
    #[error("no provider configured for this mode")]
    Missing,
    #[error("providers temporarily unavailable, see /stats")]
    Cooling,
    #[error("DuckDuckGo refused the request or is cooling down")]
    Blocked,
    #[error("upstream request failed")]
    Remote,
    #[error("upstream hostname resolution failed")]
    Dns,
    #[error("upstream HTTP {0}")]
    Status(StatusCode),
    #[error("timeout")]
    Timeout,
    #[error("unsupported content type")]
    Format,
    #[error("document exceeds 4 MiB")]
    Size,
    #[error("database error")]
    Db(#[from] duckdb::Error),
    #[error("legacy cache import failed")]
    Legacy(#[from] rusqlite::Error),
    #[error("cannot inspect legacy cache path")]
    LegacyPath,
    #[error("serialization error")]
    Json(#[from] serde_json::Error),
    #[error("worker failed")]
    Worker(#[from] tokio::task::JoinError),
}
impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            Self::Timeout
        } else if let Some(s) = e.status() {
            Self::Status(s)
        } else {
            Self::Remote
        }
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let code = match self {
            Self::Invalid(_) => 400,
            Self::Cooling | Self::Missing | Self::Blocked => 503,
            Self::Timeout => 504,
            Self::Size => 413,
            Self::Format => 415,
            Self::Dns | Self::Remote | Self::Status(_) => 502,
            _ => 500,
        };
        (
            StatusCode::from_u16(code).expect("fixed status"),
            Json(serde_json::json!({"error":self.to_string()})),
        )
            .into_response()
    }
}
pub type Result<T> = std::result::Result<T, Error>;
