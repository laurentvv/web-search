use crate::models::*;
use duckdb::{Connection, OptionalExt, params};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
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
    pub fn persistent(path: &str, legacy: &str) -> Result<Self> {
        let cache = Self::open(path)?;
        if Path::new(legacy)
            .try_exists()
            .map_err(|_| Error::LegacyPath)?
        {
            let mut db = cache.0.lock().unwrap_or_else(|e| e.into_inner());
            db.execute_batch("CREATE TABLE IF NOT EXISTS migrations(id VARCHAR PRIMARY KEY)")?;
            let imported: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM migrations WHERE id='sqlite_v1')",
                [],
                |r| r.get(0),
            )?;
            if !imported {
                let mut src = rusqlite::Connection::open_with_flags(
                    legacy,
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )?;
                let snapshot = src.transaction()?;
                import_sqlite(&mut db, &snapshot)?;
            }
        }
        Ok(cache)
    }
    pub fn open(path: &str) -> Result<Self> {
        let flags = duckdb::Config::default()
            .threads(2)?
            .max_memory("128MB")?
            .enable_external_access(false)?;
        let db = Connection::open_with_flags(path, flags)?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS search_cache(query_hash TEXT PRIMARY KEY,query TEXT,mode TEXT,response_json TEXT,created_at BIGINT);
CREATE TABLE IF NOT EXISTS read_cache(url_hash TEXT PRIMARY KEY,url TEXT,markdown TEXT,created_at BIGINT,title TEXT);")?;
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
    pub async fn search(&self, k: String, ttl: i64) -> Result<Option<(Search, i64)>> {
        self.run(move |db| {
            let json: Option<(String,i64)> = db
                .query_row(
                    "SELECT response_json,created_at FROM search_cache WHERE query_hash=? AND created_at>?",
                    params![k, now() - ttl],
                    |r|Ok((r.get(0)?,r.get(1)?)),
                )
                .optional()?;
            json.map(|(s,t)| Ok((serde_json::from_str(&s)?,t))).transpose()
        })
        .await
    }
    pub async fn save(&self, k: String, mode: String, s: Search) -> Result<Search> {
        self.run(move |db| {
            db.execute(
                "INSERT OR REPLACE INTO search_cache VALUES(?,?,?,?,?)",
                params![k, s.query, mode, serde_json::to_string(&s)?, now()],
            )?;
            Ok(s)
        })
        .await
    }
    pub async fn page(&self, k: String, ttl: i64) -> Result<Option<(String, String, i64)>> {
        self.run(move |db| {
            Ok(db
                .query_row(
                    "SELECT title,markdown,created_at FROM read_cache WHERE url_hash=? AND created_at>?",
                    params![k, now() - ttl],
                    |r| Ok((r.get(0)?, r.get(1)?,r.get(2)?)),
                )
                .optional()?)
        })
        .await
    }
    pub async fn store(
        &self,
        k: String,
        url: String,
        p: (String, String),
    ) -> Result<(String, String)> {
        self.run(move |db| {
            db.execute(
                "INSERT OR REPLACE INTO read_cache VALUES(?,?,?,?,?)",
                params![k, url, p.1, now(), p.0],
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
    c.run(|db|{db.execute_batch("UPDATE read_cache SET created_at=created_at-61;UPDATE search_cache SET created_at=created_at-61;")?;Ok(())}).await?;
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

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn import_sqlite(db: &mut Connection, src: &rusqlite::Connection) -> Result<()> {
    let tx = db.transaction()?;
    {
        let mut old = src.prepare(
            "SELECT query_hash, query, mode, response_json, created_at FROM search_cache",
        )?;
        let mut rows = old.query([])?;
        let mut insert =
            tx.prepare("INSERT INTO search_cache VALUES (?,?,?,?,?) ON CONFLICT DO NOTHING")?;
        while let Some(row) = rows.next()? {
            insert.execute(params![
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?
            ])?;
        }
    }
    {
        let mut old =
            src.prepare("SELECT url_hash,url,markdown,created_at,title FROM read_cache")?;
        let mut rows = old.query([])?;
        let mut insert =
            tx.prepare("INSERT INTO read_cache VALUES (?,?,?,?,?) ON CONFLICT DO NOTHING")?;
        while let Some(row) = rows.next()? {
            insert.execute(params![
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?
            ])?;
        }
    }
    tx.execute("INSERT INTO migrations VALUES ('sqlite_v1')", [])?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    fn fixture() -> Result<rusqlite::Connection> {
        let src = rusqlite::Connection::open_in_memory()?;
        src.execute_batch(
            "CREATE TABLE search_cache(query_hash,query,mode,response_json,created_at);
             INSERT INTO search_cache VALUES('hash','q','web','{}',123);
             CREATE TABLE read_cache(url_hash,url,markdown,created_at,title);
             INSERT INTO read_cache VALUES('page','https://example.org','body',456,'title');",
        )?;
        Ok(src)
    }

    #[test]
    fn migration_keeps_times_and_never_overwrites_new_rows() -> Result<()> {
        let src = fixture()?;
        let cache = Cache::open(":memory:")?;
        let mut db = cache.0.lock().unwrap();
        db.execute_batch(
            "CREATE TABLE migrations(id VARCHAR PRIMARY KEY);
            INSERT INTO search_cache VALUES('hash','q','web','new',999)",
        )?;
        import_sqlite(&mut db, &src)?;
        let value: String = db.query_row("SELECT response_json FROM search_cache", [], |row| {
            row.get(0)
        })?;
        assert_eq!(value, "new");
        let page: (i64, String, String) = db.query_row(
            "SELECT created_at,title,markdown FROM read_cache",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        assert_eq!(page, (456, "title".into(), "body".into()));
        let count: i64 = db.query_row("SELECT count(*) FROM migrations", [], |row| row.get(0))?;
        assert_eq!(count, 1);
        Ok(())
    }

    #[test]
    fn failed_import_rolls_back_and_can_retry() -> Result<()> {
        let src = fixture()?;
        src.execute_batch("UPDATE read_cache SET title=NULL")?;
        let cache = Cache::open(":memory:")?;
        let mut db = cache.0.lock().unwrap();
        db.execute_batch("CREATE TABLE migrations(id VARCHAR PRIMARY KEY)")?;
        assert!(import_sqlite(&mut db, &src).is_err());
        let count: i64 = db.query_row(
            "SELECT (SELECT count(*) FROM search_cache)+(SELECT count(*) FROM migrations)",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 0);
        src.execute_batch("UPDATE read_cache SET title='fixed'")?;
        import_sqlite(&mut db, &src)?;
        let stamp: i64 = db.query_row("SELECT created_at FROM search_cache", [], |r| r.get(0))?;
        assert_eq!(stamp, 123);
        Ok(())
    }
}
