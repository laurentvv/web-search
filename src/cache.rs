use crate::models::*;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
pub fn hash(s: &str) -> String {
    use std::fmt::Write;
    let mut key = String::with_capacity(64);
    for byte in Sha256::digest(s) {
        write!(key, "{byte:02x}").expect("writing to a String is infallible");
    }
    key
}
#[derive(Clone)]
pub struct Cache(Arc<Mutex<Connection>>);
impl Cache {
    pub fn open(path: &str) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS search_cache(query_hash TEXT PRIMARY KEY,query TEXT,mode TEXT,response_json TEXT,created_at INTEGER);
CREATE TABLE IF NOT EXISTS read_cache(url_hash TEXT PRIMARY KEY,url TEXT,markdown TEXT,created_at INTEGER,title TEXT);")?;
        Ok(Self(Arc::new(Mutex::new(db))))
    }
    pub async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let db = self.0.clone();
        tokio::task::spawn_blocking(move || f(&db.lock().unwrap_or_else(|e| e.into_inner())))
            .await?
    }
    pub async fn search(&self, k: String, ttl: i64) -> Result<Option<Search>> {
        self.run(move|db|{let json:Option<String>=db.query_row("SELECT response_json FROM search_cache WHERE query_hash=? AND created_at>unixepoch()-?",params![k,ttl],|r|r.get(0)).optional()?;
Ok(json.map(|s|serde_json::from_str(&s)).transpose()?)}).await
    }
    pub async fn save(&self, k: String, mode: String, s: Search) -> Result<Search> {
        self.run(move |db| {
            db.execute(
                "INSERT OR REPLACE INTO search_cache VALUES(?,?,?,?,unixepoch())",
                params![k, s.query, mode, serde_json::to_string(&s)?],
            )?;
            Ok(s)
        })
        .await
    }
    pub async fn page(&self, k: String, ttl: i64) -> Result<Option<(String, String)>> {
        self.run(move|db|Ok(db.query_row("SELECT title,markdown FROM read_cache WHERE url_hash=? AND created_at>unixepoch()-?",params![k,ttl],|r|Ok((r.get(0)?,r.get(1)?))).optional()?)).await
    }
    pub async fn store(
        &self,
        k: String,
        url: String,
        p: (String, String),
    ) -> Result<(String, String)> {
        self.run(move |db| {
            db.execute(
                "INSERT OR REPLACE INTO read_cache VALUES(?,?,?,unixepoch(),?)",
                params![k, url, p.1, p.0],
            )?;
            Ok(p)
        })
        .await
    }
}
#[tokio::test]
async fn cache_ttl() -> Result<()> {
    let c = Cache::open(":memory:")?;
    assert!(c.page("k".into(), 60).await?.is_none());
    c.store("k".into(), "url".into(), ("title".into(), "body".into()))
        .await?;
    assert_eq!(c.page("k".into(), 60).await?.unwrap().1, "body");
    c.save(
        "s".into(),
        "web".into(),
        Search {
            query: "q".into(),
            provider: "test".into(),
            cached: false,
            results: vec![],
        },
    )
    .await?;
    assert!(c.search("s".into(), 60).await?.is_some());
    c.run(|db|{db.execute_batch("UPDATE read_cache SET created_at=unixepoch()-61;UPDATE search_cache SET created_at=unixepoch()-61;")?;Ok(())}).await?;
    assert!(c.page("k".into(), 60).await?.is_none());
    assert!(c.search("s".into(), 60).await?.is_none());
    Ok(())
}

#[test]
fn persisted_key_format() {
    assert_eq!(
        hash("hello world"),
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
    );
}
