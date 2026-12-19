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
        fetch(r, PATH, limit, parse).await
    }
}
const PATH: &str = "/crates";
fn parse(v: &Value) -> Option<SearchResult> {
    Some(SearchResult {
        title: v["name"].as_str()?.into(),
        url: format!("https://crates.io/crates/{}", v["id"].as_str()?),
        snippet: field(v, "description"),
    })
}
#[test]
fn response_fixture() {
    let body: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/crates.json")).unwrap();
    let item = parse(&body.pointer(PATH).unwrap()[0]).unwrap();
    assert_eq!(item.title, "Example");
    assert_eq!(item.snippet, "Text");
    assert!(item.url.starts_with("https://"));
}
