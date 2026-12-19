use super::*;
pub struct Provider(pub Client, pub Option<String>);
#[async_trait]
impl SearchProvider for Provider {
    fn name(&self) -> &'static str {
        "github"
    }
    async fn search(&self, q: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let r = {
            let r = self
                .0
                .get("https://api.github.com/search/repositories")
                .query(&[("q", q), ("per_page", &limit.to_string())]);
            if let Some(token) = &self.1 {
                r.bearer_auth(token)
            } else {
                r
            }
        };
        fetch(r, "/items", limit, |v| {
            Some(SearchResult {
                title: v["full_name"].as_str()?.into(),
                url: v["html_url"].as_str()?.into(),
                snippet: field(v, "description"),
            })
        })
        .await
    }
}
