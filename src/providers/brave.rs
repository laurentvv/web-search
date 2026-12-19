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
        fetch(r, PATH, limit, parse).await
    }
}
const PATH: &str = "/web/results";
fn parse(v: &Value) -> Option<SearchResult> {
    Some(SearchResult {
        title: v["title"].as_str()?.into(),
        url: v["url"].as_str()?.into(),
        snippet: field(v, "description"),
    })
}
#[test]
fn response_fixture() {
    let body: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/brave.json")).unwrap();
    let item = parse(&body.pointer(PATH).unwrap()[0]).unwrap();
    assert_eq!(item.title, "Example");
    assert_eq!(item.snippet, "Text");
    assert!(item.url.starts_with("https://"));
}
