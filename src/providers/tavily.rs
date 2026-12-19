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
        fetch(r, PATH, limit, parse).await
    }
}
const PATH: &str = "/results";
fn parse(v: &Value) -> Option<SearchResult> {
    Some(SearchResult {
        title: v["title"].as_str()?.into(),
        url: v["url"].as_str()?.into(),
        snippet: field(v, "content"),
    })
}
#[test]
fn response_fixture() {
    let body: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/tavily.json")).unwrap();
    let item = parse(&body.pointer(PATH).unwrap()[0]).unwrap();
    assert_eq!(item.title, "Example");
    assert_eq!(item.snippet, "Text");
    assert!(item.url.starts_with("https://"));
}
