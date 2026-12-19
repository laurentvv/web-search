use crate::models::*;
use reqwest::{Url, header};
use scraper::{Html, Selector};
use std::net::IpAddr;
fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(a) => {
            let [x, y, ..] = a.octets();
            !(a.is_private()
                || a.is_loopback()
                || a.is_link_local()
                || a.is_documentation()
                || x == 0
                || x >= 224
                || (x == 100 && (64..128).contains(&y))
                || (x == 198 && (18..=19).contains(&y))
                || (x == 192 && y == 0))
        }
        IpAddr::V6(a) => {
            let [x, y, ..] = a.segments();
            (0x2000..0x4000).contains(&x)
                && x != 0x2002
                && !(x == 0x2001 && (y < 512 || y == 0xdb8))
        }
    }
}
pub async fn fetch(mut url: Url) -> Result<(String, String)> {
    for _ in 0..6 {
        if !matches!(url.scheme(), "http" | "https")
            || url.password().is_some()
            || !url.username().is_empty()
        {
            return Err(Error::Invalid("public HTTP(S) URL required"));
        }
        let host = url
            .host_str()
            .ok_or(Error::Invalid("host"))?
            .trim_matches(['[', ']']);
        let port = url.port_or_known_default().ok_or(Error::Invalid("port"))?;
        let addresses: Vec<_> = tokio::net::lookup_host((host, port))
            .await
            .map_err(|_| Error::Dns)?
            .collect();
        if addresses.is_empty() {
            return Err(Error::Dns);
        }
        if addresses.iter().any(|a| !public(a.ip())) {
            return Err(Error::Invalid("public addresses only"));
        }
        let mut r = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(host, &addresses)
            .user_agent("SearchGateway/0.1")
            .default_headers({
                let mut headers = header::HeaderMap::new();
                headers.insert(
                    header::ACCEPT_LANGUAGE,
                    header::HeaderValue::from_static("fr-FR,fr;q=0.9,en;q=0.7"),
                );
                headers.insert(
                    header::ACCEPT,
                    header::HeaderValue::from_static(
                        "text/html,application/xhtml+xml,text/plain,application/json;q=0.9",
                    ),
                );
                headers
            })
            .build()?
            .get(url.clone())
            .send()
            .await?
            .error_for_status()?;
        if r.status().is_redirection() {
            url = url
                .join(
                    r.headers()
                        .get(header::LOCATION)
                        .and_then(|v| v.to_str().ok())
                        .ok_or(Error::Remote)?,
                )
                .map_err(|_| Error::Remote)?;
            continue;
        }
        let mime = r
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let html = matches!(mime.as_str(), "text/html" | "application/xhtml+xml");
        if !(html
            || mime.starts_with("text/")
            || mime == "application/json"
            || mime.ends_with("+json"))
        {
            return Err(Error::Format);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = r.chunk().await? {
            if bytes.len() + chunk.len() > 4194304 {
                return Err(Error::Size);
            }
            bytes.extend_from_slice(&chunk)
        }
        return tokio::task::spawn_blocking(move || {
            let s = String::from_utf8_lossy(&bytes);
            if html {
                clean(&s)
            } else {
                Ok((String::new(), s.into_owned()))
            }
        })
        .await?;
    }
    Err(Error::Remote)
}
fn clean(s: &str) -> Result<(String, String)> {
    let doc = Html::parse_document(s);
    let first = |tag: &str| {
        doc.select(&Selector::parse(tag).expect("fixed selector"))
            .next()
    };
    let title = first("title")
        .or_else(|| first("h1"))
        .map(|e| e.text().collect::<String>().trim().to_owned())
        .unwrap_or_default();
    let body = first("main")
        .or_else(|| first("article"))
        .or_else(|| first("body"))
        .unwrap_or_else(|| doc.root_element());
    let md = htmd::HtmlToMarkdown::builder()
        .skip_tags(vec![
            "script", "style", "nav", "footer", "noscript", "aside", "form",
        ])
        .build()
        .convert(body.inner_html())
        .map_err(|_| Error::Remote)?;
    let mut out = String::new();
    for line in md.trim().lines() {
        if line.trim().is_empty() {
            if !out.ends_with("\n\n") {
                out.push('\n')
            }
        } else {
            out.push_str(line);
            out.push('\n')
        }
    }
    Ok((title, out.trim_end().into()))
}
pub fn truncate(md: &mut String, n: usize) -> bool {
    if let Some((i, _)) = md.char_indices().nth(n) {
        md.truncate(i);
        true
    } else {
        false
    }
}
#[test]
fn extraction() {
    let (title,mut md)=clean("<title>test</title><main><nav>bad</nav><script>bad</script><style>bad</style><h1>Été</h1><footer>bad</footer></main>").unwrap();
    assert_eq!(title, "test");
    assert_eq!(md, "# Été");
    assert!(!truncate(&mut md, 5));
    assert!(truncate(&mut md, 3));
    assert_eq!(md, "# É");
}
#[test]
fn local_addresses() {
    for s in ["127.0.0.1", "::1", "::ffff:10.1.1.1", "169.254.169.254"] {
        assert!(!public(s.parse().unwrap()))
    }
}
