use crate::metrics::Metrics;
use crate::{config::key, models::*, providers::*};
use reqwest::Client;
use std::time::Duration;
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
async fn request(
    p: &dyn SearchProvider,
    q: &str,
    limit: usize,
    metrics: &Metrics,
    cooldown: Duration,
    budget: Duration,
) -> Result<Vec<SearchResult>> {
    if !metrics.begin(p.name()) {
        return Err(Error::Cooling);
    }
    let result = tokio::time::timeout(budget, p.search(q, limit))
        .await
        .unwrap_or(Err(Error::Timeout));
    if let Err(e) = &result {
        metrics.fail(p.name(), cooldown);
        tracing::warn!(provider=p.name(),error=%e,"search failed");
    }
    result
}
pub async fn fallback(
    chain: &Chain,
    q: String,
    limit: usize,
    metrics: &Metrics,
    cooldown: Duration,
) -> Result<Search> {
    let mut last = Error::Missing;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(9);
    for (i, p) in chain.iter().enumerate() {
        let budget = deadline.saturating_duration_since(tokio::time::Instant::now())
            / (chain.len() - i) as u32;
        match request(p.as_ref(), &q, limit, metrics, cooldown, budget).await {
            Ok(results) => {
                return Ok(Search {
                    query: q,
                    results,
                    provider: p.name().into(),
                    cached: false,
                });
            }
            Err(Error::Cooling) if !matches!(last, Error::Missing) => {}
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub async fn multi(
    chain: &Chain,
    q: String,
    limit: usize,
    metrics: &Metrics,
    cooldown: Duration,
    domain: Option<&str>,
) -> Result<Search> {
    let replies = futures_util::future::join_all(chain.iter().map(|p| {
        request(
            p.as_ref(),
            &q,
            limit,
            metrics,
            cooldown,
            Duration::from_secs(8),
        )
    }))
    .await;
    let mut names = vec![];
    let mut lists = vec![];
    let mut last = Error::Missing;
    for (p, reply) in chain.iter().zip(replies) {
        match reply {
            Ok(rows) => {
                names.push(p.name());
                lists.push(rows);
            }
            Err(e) => last = e,
        }
    }
    if names.is_empty() {
        return Err(last);
    }
    Ok(Search {
        query: q,
        provider: names.join("+"),
        cached: false,
        results: fuse(lists, limit, domain),
    })
}

// Reciprocal rank fusion. Each engine votes at most once per canonical URL.
fn fuse(lists: Vec<Vec<SearchResult>>, limit: usize, domain: Option<&str>) -> Vec<SearchResult> {
    use std::collections::{HashMap, HashSet};
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut scores: Vec<(f64, SearchResult)> = Vec::new();
    for list in lists {
        let mut seen = HashSet::new();
        for (i, mut row) in list.into_iter().enumerate() {
            let Ok(mut url) = reqwest::Url::parse(&row.url) else {
                continue;
            };
            if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
                continue;
            }
            if domain.is_some_and(|d| !crate::host_matches(url.host_str().unwrap_or_default(), d)) {
                continue;
            }
            url.set_fragment(None);
            let key = url.to_string();
            if !seen.insert(key.clone()) {
                continue;
            }
            let vote = 1.0 / (61 + i) as f64;
            if let Some(&j) = index.get(&key) {
                scores[j].0 += vote;
                if scores[j].1.snippet.is_empty() {
                    scores[j].1.snippet = row.snippet
                }
            } else {
                index.insert(key.clone(), scores.len());
                row.url = key;
                scores.push((vote, row));
            }
        }
    }
    scores.sort_by(|a, b| b.0.total_cmp(&a.0));
    scores.into_iter().take(limit).map(|(_, r)| r).collect()
}
#[test]
fn consensus_beats_a_single_engine() {
    let row = |s: &str| SearchResult {
        url: format!("https://example.org/{s}"),
        title: s.into(),
        snippet: String::new(),
    };
    let rows = fuse(
        vec![
            vec![row("a"), row("a"), row("b#fragment")],
            vec![row("b"), row("c")],
        ],
        3,
        None,
    );
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].url, "https://example.org/b");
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
    let metrics = Metrics::default();
    assert_eq!(
        fallback(&chain, "rust".into(), 5, &metrics, Duration::from_secs(60))
            .await
            .unwrap()
            .provider,
        "second"
    );
    let result = fallback(&chain, "rust".into(), 5, &metrics, Duration::from_secs(60))
        .await
        .unwrap();
    assert_eq!(result.provider, "second");
    let report = metrics.report(vec!["first", "second"]);
    assert_eq!(report["providers"]["first"]["calls"], 1);
    assert_eq!(report["providers"]["first"]["skipped"], 1);
    assert_eq!(report["providers"]["second"]["calls"], 2);
}

#[tokio::test]
async fn first_success_never_calls_another_engine() {
    struct Engine(&'static str);
    #[async_trait::async_trait]
    impl SearchProvider for Engine {
        fn name(&self) -> &'static str {
            self.0
        }
        async fn search(&self, _: &str, _: usize) -> Result<Vec<SearchResult>> {
            assert_eq!(self.0, "first");
            Ok(vec![SearchResult {
                title: "result".into(),
                url: "https://example.org".into(),
                snippet: String::new(),
            }])
        }
    }
    let chain: Chain = vec![Box::new(Engine("first")), Box::new(Engine("second"))];
    let metrics = Metrics::default();
    let result = fallback(&chain, "query".into(), 5, &metrics, Duration::from_secs(60))
        .await
        .unwrap();
    assert_eq!(result.provider, "first");
    let report = metrics.report(vec!["first", "second"]);
    assert_eq!(report["providers"]["first"]["calls"], 1);
    assert_eq!(report["providers"]["second"]["calls"], 0);
}

#[test]
fn off_domain_consensus_cannot_displace_a_scoped_result() {
    let row = |url: &str| SearchResult {
        title: String::new(),
        snippet: String::new(),
        url: url.into(),
    };
    let lists = vec![
        vec![row("https://off.example/")],
        vec![
            row("https://off.example/"),
            row("https://www.keep.example/"),
        ],
    ];
    let rows = fuse(lists, 1, Some("keep.example"));
    assert_eq!(rows[0].url, "https://www.keep.example/");
}
