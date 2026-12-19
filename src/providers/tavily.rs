use super::*;
pub struct Provider(pub Client, pub String);
#[async_trait]
impl SearchProvider for Provider {
    fn name(&self) -> &'static str {
        "tavily"
    }
    async fn search(&self, q: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let r = self
            .0
            .post("https://api.tavily.com/search")
            .bearer_auth(&self.1)
            .json(&serde_json::json!({"query":q,"max_results":limit,"search_depth":"basic"}));
        fetch(r, "/results", limit, |v| {
            Some(SearchResult {
                title: v["title"].as_str()?.into(),
                url: v["url"].as_str()?.into(),
                snippet: field(v, "content"),
            })
        })
        .await
    }
}
