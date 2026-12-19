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
        fetch(r, PATH, limit, parse).await
    }
}
const PATH: &str = "/items";
fn parse(v: &Value) -> Option<SearchResult> {
    Some(SearchResult {
        title: v["full_name"].as_str()?.into(),
        url: v["html_url"].as_str()?.into(),
        snippet: field(v, "description"),
    })
}
#[test]
fn response_fixture() {
    let body: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/github.json")).unwrap();
    let item = parse(&body.pointer(PATH).unwrap()[0]).unwrap();
    assert_eq!(item.title, "Example");
    assert_eq!(item.snippet, "Text");
    assert!(item.url.starts_with("https://"));
}
