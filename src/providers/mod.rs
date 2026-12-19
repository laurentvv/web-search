use crate::models::*;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;
pub mod brave;
pub mod crates;
pub mod duckduckgo;
pub mod github;
pub mod jina;
pub mod tavily;
pub type ProviderError = Error;
#[async_trait]
pub trait SearchProvider: Send + Sync {
    fn name(&self) -> &'static str;
    async fn search(
        &self,
        query: &str,
        limit: usize,
    ) -> std::result::Result<Vec<SearchResult>, ProviderError>;
}
async fn fetch(
    r: reqwest::RequestBuilder,
    path: &str,
    limit: usize,
    parse: fn(&Value) -> Option<SearchResult>,
) -> Result<Vec<SearchResult>> {
    let v = r.send().await?.error_for_status()?.json::<Value>().await?;
    v.pointer(path)
        .and_then(Value::as_array)
        .ok_or(Error::Remote)?
        .iter()
        .take(limit)
        .map(|item| parse(item).ok_or(Error::Remote))
        .collect()
}
fn field(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().into()
}
