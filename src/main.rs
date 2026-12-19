mod cache;
mod config;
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
    #[serde(default)]
    nocache: bool,
}
#[derive(Deserialize)]
struct ReadParams {
    url: String,
    max_chars: Option<usize>,
    #[serde(default)]
    nocache: bool,
}
async fn search(State(a): State<Shared>, Query(p): Query<SearchParams>) -> Result<Json<Search>> {
    let q = p.q.trim().to_owned();
    if q.is_empty() {
        return Err(Error::Invalid("q"));
    }
    let limit = p.limit.unwrap_or(5).clamp(1, 10);
    let mode = p.mode.unwrap_or_else(|| "web".into());
    let chain = a.routes.select(&mode)?;
    let k = hash(&format!("{mode}:{limit}:{q}"));
    if !p.nocache
        && let Some(mut s) = a.db.search(k.clone(), a.cfg.search).await?
    {
        s.cached = true;
        return Ok(Json(s));
    }
    let s = router::fallback(chain, q, limit).await?;
    Ok(Json(a.db.save(k, mode, s).await?))
}
async fn read(State(a): State<Shared>, Query(p): Query<ReadParams>) -> Result<Json<Read>> {
    let url = reqwest::Url::parse(&p.url).map_err(|_| Error::Invalid("url"))?;
    let k = hash(url.as_str());
    let hit = if p.nocache {
        None
    } else {
        a.db.page(k.clone(), a.cfg.read).await?
    };
    let cached = hit.is_some();
    let (title, mut markdown) = if let Some(page) = hit {
        page
    } else {
        let page = tokio::time::timeout(Duration::from_secs(a.cfg.timeout), reader::fetch(url))
            .await
            .map_err(|_| Error::Timeout)??;
        a.db.store(k, p.url.clone(), page).await?
    };
    let truncated = reader::truncate(&mut markdown, p.max_chars.unwrap_or(15000));
    Ok(Json(Read {
        url: p.url,
        title,
        markdown,
        cached,
        truncated,
    }))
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
        db: Cache::persistent("cache.duckdb", "cache.db")?,
        cfg,
        routes: router::Routes::new(client),
    });
    let app = Router::new()
        .route("/health", get(health))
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
        db: Cache::open(":memory:").unwrap(),
        cfg: Config::load().unwrap(),
        routes: router::Routes::new(client.clone()),
    });
    let app = Router::new()
        .route("/health", get(health))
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
