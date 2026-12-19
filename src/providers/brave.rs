use super::*;
pub struct Provider(pub Client, pub String);
#[async_trait]
impl SearchProvider for Provider {
    fn name(&self) -> &'static str {
        "brave"
    }
    async fn search(&self, q: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let r = self
            .0
            .get("https://api.search.brave.com/res/v1/web/search")
            .header("X-Subscription-Token", &self.1)
            .query(&[("q", q), ("count", &limit.to_string())]);
        fetch(r, "/web/results", limit, |v| {
            Some(SearchResult {
                title: v["title"].as_str()?.into(),
                url: v["url"].as_str()?.into(),
                snippet: field(v, "description"),
            })
        })
        .await
    }
}
