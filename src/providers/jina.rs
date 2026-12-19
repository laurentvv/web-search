use super::*;
pub struct Provider(pub Client, pub String);
#[async_trait]
impl SearchProvider for Provider {
    fn name(&self) -> &'static str {
        "jina"
    }
    async fn search(&self, q: &str, limit: usize) -> Result<Vec<SearchResult>> {
        let r = {
            let mut u = reqwest::Url::parse("https://s.jina.ai/").expect("fixed URL");
            u.path_segments_mut().map_err(|_| Error::Remote)?.push(q);
            self.0
                .get(u)
                .bearer_auth(&self.1)
                .header("Accept", "application/json")
        };
        fetch(r, "/data", limit, |v| {
            Some(SearchResult {
                title: v["title"].as_str()?.into(),
                url: v["url"].as_str()?.into(),
                snippet: field(v, "description"),
            })
        })
        .await
    }
}
