mod cache;
mod config;
mod metrics;
mod models;
mod providers;
mod reader;
mod router;
use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use cache::{Cache, hash};
use config::Config;
use models::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
struct App {
    metrics: metrics::Metrics,
    db: Cache,
    cfg: Config,
    routes: router::Routes,
}
type Shared = Arc<App>;
#[derive(Deserialize)]
struct SearchParams {
    q: String,
    limit: Option<usize>,
    mode: Option<String>,
    domain: Option<String>,
    #[serde(default)]
    multi: bool,
    #[serde(default)]
    nocache: bool,
    max_age: Option<i64>,
}
#[derive(Deserialize)]
struct ReadParams {
    url: String,
    max_chars: Option<usize>,
    #[serde(default)]
    nocache: bool,
    max_age: Option<i64>,
}
type Timed<T> = ([(axum::http::HeaderName, String); 1], Json<T>);
fn timed<T>(data: T, stamp: i64) -> Timed<T> {
    (
        [(
            axum::http::header::AGE,
            (cache::now() - stamp).max(0).to_string(),
        )],
        Json(data),
    )
}
fn domain(value: &str) -> Result<String> {
    let host = value.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.len() > 253
        || !host.contains('.')
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || host.parse::<std::net::IpAddr>().is_ok()
    {
        return Err(Error::Invalid("domain must be a DNS hostname"));
    }
    Ok(host)
}
fn host_matches(host: &str, domain: &str) -> bool {
    let host = host.trim_end_matches('.');
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}
fn matches_domain(url: &str, d: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| host_matches(h, d))
    })
}
fn effective_ttl(requested: Option<i64>, configured: i64) -> Result<i64> {
    match requested {
        Some(age) if age < 0 => Err(Error::Invalid("max_age must be non-negative")),
        Some(age) => Ok(age.min(configured)),
        None => Ok(configured),
    }
}
async fn stats(State(a): State<Shared>) -> Json<Value> {
    Json(a.metrics.report(a.routes.names()))
}

async fn search(State(a): State<Shared>, Query(p): Query<SearchParams>) -> Result<Timed<Search>> {
    let q = p.q.trim().to_owned();
    if q.is_empty() {
        return Err(Error::Invalid("q"));
    }
    let limit = p.limit.unwrap_or(5).clamp(1, 10);
    let mode = p.mode.unwrap_or_else(|| "web".into());
    let chain = a.routes.select(&mode)?;
    let domain = p.domain.as_deref().map(domain).transpose()?;
    if mode != "web" && (p.multi || domain.is_some()) {
        return Err(Error::Invalid("domain and multi require mode=web"));
    }
    let k = if domain.is_some() || p.multi {
        hash(&format!(
            "scoped:{}:{}:{limit}:{q}",
            p.multi,
            domain.as_deref().unwrap_or_default()
        ))
    } else {
        hash(&format!("{mode}:{limit}:{q}"))
    };
    let ttl = effective_ttl(p.max_age, a.cfg.search)?;
    if !p.nocache
        && ttl > 0
        && let Some((mut s, stamp)) = a.db.search(k.clone(), ttl).await?
    {
        s.cached = true;
        a.metrics.cache("search", true);
        return Ok(timed(s, stamp));
    }
    a.metrics.cache("search", false);
    let remote = domain
        .as_ref()
        .map_or_else(|| q.clone(), |d| format!("site:{d} {q}"));
    let cooldown = Duration::from_secs(a.cfg.cooldown);
    let mut s = if p.multi {
        router::multi(
            chain,
            remote,
            limit,
            &a.metrics,
            cooldown,
            domain.as_deref(),
        )
        .await?
    } else {
        router::fallback(chain, remote, limit, &a.metrics, cooldown).await?
    };
    if !p.multi
        && let Some(d) = domain
    {
        s.results.retain(|row| matches_domain(&row.url, &d));
    }
    s.query = q;
    Ok(timed(a.db.save(k, mode, s).await?, cache::now()))
}
async fn read(State(a): State<Shared>, Query(p): Query<ReadParams>) -> Result<Timed<Read>> {
    let url = reqwest::Url::parse(&p.url).map_err(|_| Error::Invalid("url"))?;
    let k = hash(url.as_str());
    let ttl = effective_ttl(p.max_age, a.cfg.read)?;
    let hit = if p.nocache || ttl == 0 {
        None
    } else {
        a.db.page(k.clone(), ttl).await?
    };
    let cached = hit.is_some();
    a.metrics.cache("read", cached);
    let (title, mut markdown, stamp) = if let Some(page) = hit {
        page
    } else {
        let page = tokio::time::timeout(Duration::from_secs(a.cfg.timeout), reader::fetch(url))
            .await
            .map_err(|_| Error::Timeout)??;
        let (title, md) = a.db.store(k, p.url.clone(), page).await?;
        (title, md, cache::now())
    };
    let truncated = reader::truncate(&mut markdown, p.max_chars.unwrap_or(15000));
    Ok(timed(
        Read {
            url: p.url,
            title,
            markdown,
            cached,
            truncated,
        },
        stamp,
    ))
}
async fn health(State(a): State<Shared>) -> Result<Json<Value>> {
    let counts =
        a.db.run(|db| {
            Ok(db.query_row(
                "SELECT (SELECT count(*) FROM search_cache),(SELECT count(*) FROM read_cache)",
                [],
                |r| Ok(json!({"search":r.get::<_,i64>(0)?,"read":r.get::<_,i64>(1)?})),
            )?)
        })
        .await?;
    Ok(Json(
        json!({"providers":a.routes.names(),"cache":counts,"cache_backend":"duckdb"}),
    ))
}
#[tokio::main]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    if std::path::Path::new(".env").exists() {
        dotenvy::from_path(".env")
            .map_err(|_| "Cannot load .env. Quote values containing spaces.")?;
    }
    tracing_subscriber::fmt::init();
    let cfg = Config::load()?;
    let client = reqwest::Client::builder()
        .user_agent(
            config::key("USER_AGENT")
                .unwrap_or_else(|| "search-gateway/0.1 (local Rust documentation search)".into()),
        )
        .timeout(Duration::from_secs(cfg.timeout))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let listener = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.port)).await?;
    let shared = Arc::new(App {
        metrics: metrics::Metrics::default(),
        db: Cache::persistent("cache.duckdb", "cache.db")?,
        cfg,
        routes: router::Routes::new(client),
    });
    let app = Router::new()
        .route("/health", get(health))
        .route("/stats", get(stats))
        .route("/search", get(search))
        .route("/read", get(read))
        .with_state(shared);
    tracing::info!("Listening on {}", listener.local_addr()?);
    axum::serve(listener, app).await?;
    Ok(())
}
#[tokio::test]
#[ignore = "uses public network"]
async fn live_http() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client = reqwest::Client::builder()
        .user_agent("search-gateway/0.1 (Rust documentation search)")
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let shared = Arc::new(App {
        metrics: metrics::Metrics::default(),
        db: Cache::open(":memory:").unwrap(),
        cfg: Config::load().unwrap(),
        routes: router::Routes::new(client.clone()),
    });
    let app = Router::new()
        .route("/health", get(health))
        .route("/stats", get(stats))
        .route("/search", get(search))
        .route("/read", get(read))
        .with_state(shared);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut responses = vec![];
    for path in [
        "health",
        "search?mode=github&q=tokio&limit=1",
        "search?mode=crates&q=tokio&limit=1",
        "read?url=https://www.rust-lang.org/&max_chars=5",
        "read?url=https://www.rust-lang.org/",
        "health",
    ] {
        let v = client
            .get(format!("http://{addr}/{path}"))
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        println!("{v}");
        responses.push(v);
    }
    assert_eq!(responses[5]["cache"]["search"], 2);
    assert_eq!(responses[3]["truncated"], true);
    assert_eq!(responses[4]["cached"], true);
    assert_eq!(responses[4]["truncated"], false);
}

#[test]
fn scoped_domains() {
    assert_eq!(domain("Babelio.com").unwrap(), "babelio.com");
    assert!(matches_domain(
        "https://www.babelio.com/page",
        "babelio.com"
    ));
    assert!(!matches_domain(
        "https://notbabelio.com/page",
        "babelio.com"
    ));
    assert!(!matches_domain(
        "https://babelio.com.example.org",
        "babelio.com"
    ));
    for bad in [
        "localhost",
        "127.0.0.1",
        "https://example.org",
        "a.com OR b.net",
        "a..com",
    ] {
        assert!(domain(bad).is_err());
    }
}

#[test]
fn no_fanout_or_refresh_by_default() {
    let params: SearchParams = serde_json::from_value(json!({"q":"example"})).unwrap();
    assert!(!params.multi);
    assert!(!params.nocache);
    assert!(params.max_age.is_none());
}

#[test]
fn freshness_never_turns_a_negative_age_into_a_refresh() {
    assert!(effective_ttl(Some(-1), 60).is_err());
    assert_eq!(effective_ttl(Some(0), 60).unwrap(), 0);
    assert_eq!(effective_ttl(Some(90), 60).unwrap(), 60);
    assert_eq!(effective_ttl(None, 60).unwrap(), 60);
}
