use super::*;
pub struct Provider(pub Client);
#[async_trait]
impl SearchProvider for Provider {
    fn name(&self) -> &'static str {
        "crates"
    }
    async fn search(&self, q: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let r = self
            .0
            .get("https://crates.io/api/v1/crates")
            .query(&[("q", q), ("per_page", &limit.to_string())]);
        fetch(r, "/crates", limit, |v| {
            Some(SearchResult {
                title: v["name"].as_str()?.into(),
                url: format!("https://crates.io/crates/{}", v["id"].as_str()?),
                snippet: field(v, "description"),
            })
        })
        .await
    }
}
