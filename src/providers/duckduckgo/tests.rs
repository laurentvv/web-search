use super::*;

#[test]
fn duckduckgo_html_parsing() {
    let page = r#"
 <div class="result result--ad"><a class="result__a" href="https://ads.example/">AD</a></div>
 <div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2Fa%3Fx%3D1%26y%3D2">Édition <b>libre</b></a><span class="result__snippet">A &amp; B</span></div>
 <div class="result"><a class="result__a" href="https://example.org/a?x=1&amp;y=2#dup">dup</a></div>
 <div class="result"><a class="result__a" href="javascript:void()">invalid</a></div>
 <div class="result"><a class="result__a" href="https://example.net">next</a></div>"#;
    let rows = parse(page, 8).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].url, "https://example.org/a?x=1&y=2");
    assert_eq!(rows[0].title, "Édition libre");
    assert_eq!(rows[0].snippet, "A & B");
    assert_eq!(parse(page, 1).unwrap().len(), 1);
}

#[test]
fn duckduckgo_lite_skips_advertisements() {
    let s = r#"<table>
 <tr><td><a href="//duckduckgo.com/y.js?ad_domain=ads.example" class="result-link">Ad</a></td></tr>
 <tr><td class="result-snippet">Sponsored</td></tr>
 <tr class="sponsored"><td><a href="https://ad.example" class="result-link">AD</a></td></tr>
 <tr><td><a href="https://example.org" class="result-link">OK</a></td></tr>
 <tr><td class="result-snippet">Real</td></tr></table>"#;
    let rows = parse(s, 5).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].snippet, "Real");
}

#[test]
fn duckduckgo_refusals_stop_both_endpoints() {
    for code in [202, 403, 429] {
        assert!(matches!(status(code), Err(Error::Blocked)));
    }
    assert!(matches!(
        parse("<form id='challenge-form'></form>", 5),
        Err(Error::Blocked)
    ));
    assert!(matches!(
        parse("<div class='anomaly-modal'></div>", 5),
        Err(Error::Blocked)
    ));
}
#[test]
fn genuine_empty_and_unknown_are_distinct() {
    assert!(
        parse("<div class='no-results'></div>", 5)
            .unwrap()
            .is_empty()
    );
    assert!(matches!(parse("<html></html>", 5), Err(Error::Remote)));
}
#[test]
fn cooldown_doubles_and_caps() {
    let mut rest = Rest::default();
    for secs in [300, 600, 1200, 1800, 1800] {
        let now = Instant::now();
        rest.block(now);
        assert_eq!(rest.until, Some(now + Duration::from_secs(secs)));
    }
}

#[tokio::test]
async fn duckduckgo_lite_fallback_on_empty_html() {
    use axum::{Router, http::StatusCode, routing::get};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let hits = Arc::new(AtomicUsize::new(0));
    let calls = hits.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app=Router::new()
 .route("/html",get(move ||async move{"<html></html>"}))
 .route("/lite",get(||async{"<table><tr><td><a class='result-link' href='https://example.org'>Lite</a></td></tr></table>"}))
 .route("/refusal",get(move ||{
 calls.fetch_add(1,Ordering::SeqCst);
 async{StatusCode::ACCEPTED}
 }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut p = Provider::new(Client::builder().no_proxy().build().unwrap());
    p.endpoints = [format!("{base}/html"), format!("{base}/lite")];
    assert_eq!(p.search("query", 5).await.unwrap()[0].title, "Lite");
    p.endpoints[0] = format!("{base}/refusal");
    for _ in 0..2 {
        assert!(matches!(p.search("query", 5).await, Err(Error::Blocked)));
    }
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}
