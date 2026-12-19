use crate::{config::key, models::*, providers::*};
use reqwest::Client;
type Chain = Vec<Box<dyn SearchProvider>>;
pub struct Routes {
    web: Chain,
    github: Chain,
    crates: Chain,
}
impl Routes {
    pub fn new(c: Client) -> Self {
        let mut web: Chain = vec![];
        if let Some(k) = key("BRAVE_API_KEY") {
            web.push(Box::new(brave::Provider(c.clone(), k)))
        }
        if let Some(k) = key("TAVILY_API_KEY") {
            web.push(Box::new(tavily::Provider(c.clone(), k)))
        }
        if let Some(k) = key("JINA_API_KEY") {
            web.push(Box::new(jina::Provider(c.clone(), k)))
        }
        if key("DUCKDUCKGO_ENABLED").as_deref() != Some("false") {
            web.push(Box::new(duckduckgo::Provider::new(c.clone())));
        }
        Self {
            web,
            github: vec![Box::new(github::Provider(c.clone(), key("GITHUB_TOKEN")))],
            crates: vec![Box::new(crates::Provider(c))],
        }
    }
    pub fn names(&self) -> Vec<&'static str> {
        self.web
            .iter()
            .chain(&self.github)
            .chain(&self.crates)
            .map(|p| p.name())
            .collect()
    }
    pub fn select(&self, mode: &str) -> Result<&Chain> {
        match mode {
            "web" => Ok(&self.web),
            "github" => Ok(&self.github),
            "crates" => Ok(&self.crates),
            _ => Err(Error::Invalid("mode")),
        }
    }
}
pub async fn fallback(chain: &Chain, q: String, limit: usize) -> Result<Search> {
    let mut last = Error::Missing;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(9);
    for (i, p) in chain.iter().enumerate() {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let budget = remaining / (chain.len() - i) as u32;
        match tokio::time::timeout(budget, p.search(&q, limit))
            .await
            .unwrap_or(Err(Error::Timeout))
        {
            Ok(results) => {
                return Ok(Search {
                    query: q,
                    results,
                    provider: p.name().into(),
                    cached: false,
                });
            }
            Err(e) => {
                tracing::warn!(provider=p.name(),error=%e,"search failed");
                last = e
            }
        }
    }
    Err(last)
}
#[tokio::test]
async fn fallback_429() {
    struct Mock(&'static str);
    #[async_trait::async_trait]
    impl SearchProvider for Mock {
        fn name(&self) -> &'static str {
            self.0
        }
        async fn search(&self, _: &str, _: usize) -> Result<Vec<SearchResult>> {
            if self.0 == "first" {
                Err(Error::Status(reqwest::StatusCode::TOO_MANY_REQUESTS))
            } else {
                Ok(vec![])
            }
        }
    }
    let chain: Chain = vec![Box::new(Mock("first")), Box::new(Mock("second"))];
    assert_eq!(
        fallback(&chain, "rust".into(), 5).await.unwrap().provider,
        "second"
    );
}
