use super::*;
use reqwest::Url;
use scraper::Element;
use scraper::{ElementRef, Html, Selector};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

#[cfg(test)]
mod tests;

const HTML: &str = "https://html.duckduckgo.com/html/";
const LITE: &str = "https://lite.duckduckgo.com/lite/";
#[derive(Default)]
struct Rest {
    until: Option<Instant>,
    seconds: u64,
}
impl Rest {
    fn block(&mut self, now: Instant) {
        self.seconds = (self.seconds * 2).clamp(300, 1800);
        self.until = Some(now + Duration::from_secs(self.seconds));
    }
}
pub struct Provider {
    client: Client,
    rest: Mutex<Rest>,
    endpoints: [String; 2],
}
impl Provider {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            rest: Mutex::default(),
            endpoints: [HTML.into(), LITE.into()],
        }
    }
    async fn request(&self, endpoint: &str, q: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let mut response = self.client.get(endpoint).query(&[("q", q)]).send().await?;
        status(response.status().as_u16())?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if body.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err(Error::Size);
            }
            body.extend_from_slice(&chunk);
        }
        tokio::task::spawn_blocking(move || parse(&String::from_utf8_lossy(&body), limit)).await?
    }
}
fn status(code: u16) -> Result<()> {
    match code {
        200 => Ok(()),
        202 | 403 | 429 => Err(Error::Blocked),
        _ => Err(Error::Status(
            reqwest::StatusCode::from_u16(code).map_err(|_| Error::Remote)?,
        )),
    }
}
#[async_trait]
impl SearchProvider for Provider {
    fn name(&self) -> &'static str {
        "duckduckgo"
    }
    async fn search(&self, q: &str, limit: usize) -> Result<Vec<SearchResult>> {
        // Serialize requests so concurrent misses cannot bypass a newly observed refusal.
        let mut rest = self.rest.lock().await;
        if rest.until.is_some_and(|until| until > Instant::now()) {
            return Err(Error::Blocked);
        }
        let result = match self.request(&self.endpoints[0], q, limit).await {
            Err(Error::Remote) => self.request(&self.endpoints[1], q, limit).await,
            other => other,
        };
        match &result {
            Err(Error::Blocked) => rest.block(Instant::now()),
            Ok(_) => *rest = Rest::default(),
            _ => (),
        }
        result
    }
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("constant CSS selector")
}
fn text(node: ElementRef<'_>) -> String {
    node.text()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn destination(raw: &str) -> Option<String> {
    let base = Url::parse(HTML).ok()?;
    let mut url = base.join(raw).ok()?;
    let internal = |u: &Url| {
        u.host_str()
            .is_some_and(|h| h == "duckduckgo.com" || h.ends_with(".duckduckgo.com"))
    };
    if internal(&url) {
        let (_, target) = url.query_pairs().find(|(k, _)| k == "uddg")?;
        url = Url::parse(&target).ok()?;
    }
    if internal(&url)
        || !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || url.password().is_some()
        || !url.username().is_empty()
        || url.as_str().contains("bing.com/aclick")
    {
        return None;
    }
    url.set_fragment(None);
    Some(url.into())
}
fn parse(body: &str, limit: usize) -> Result<Vec<SearchResult>> {
    let doc = Html::parse_document(body);
    let has = |css| doc.select(&selector(css)).next().is_some();
    if has(
        "#challenge-form, #anomaly-modal, .anomaly-modal, form[action*='anomaly.js'], .anomaly-modal__title",
    ) {
        return Err(Error::Blocked);
    }
    if has(".no-results, .result--no-result") {
        return Ok(vec![]);
    }
    let links = selector(".result__title a, a.result__a, a.result__url, a.result-link");
    let snippet = selector(".result__snippet, td.result-snippet");
    let mut rows = vec![];
    let mut seen = HashSet::new();
    for row in doc.select(&selector(".result, .web-result, tr")) {
        if row
            .value()
            .classes()
            .any(|c| c.contains("sponsored") || c.starts_with("result--ad"))
        {
            continue;
        }
        let Some(link) = row.select(&links).next() else {
            continue;
        };
        let Some(url) = link.attr("href").and_then(destination) else {
            continue;
        };
        let title = text(link);
        if title.is_empty() || !seen.insert(url.clone()) {
            continue;
        }
        let desc = if row.value().name() == "tr" {
            row.next_sibling_element()
                .and_then(|next| next.select(&snippet).next())
        } else {
            row.select(&snippet).next()
        };
        rows.push(SearchResult {
            title,
            url,
            snippet: desc.map(text).unwrap_or_default(),
        });
        if rows.len() == limit {
            break;
        }
    }
    if rows.is_empty() {
        Err(Error::Remote)
    } else {
        Ok(rows)
    }
}
