# Search Gateway

Build with Rust 1.100.1 and native build tools (C compiler and CMake for bundled SQLite and the TLS backend). Run the standalone executable from a writable directory. No Docker or external database required.

~~~bash
cp .env.example .env  # first setup only
cargo run --release --locked
~~~

The example selects port 8788 to avoid conflicts. Without configuration the service listens on 127.0.0.1:8787. Process variables override .env in the working directory. Keep this unauthenticated service on loopback.

~~~bash
curl 'http://127.0.0.1:8788/health'
curl 'http://127.0.0.1:8788/search?mode=github&q=tokio&limit=1'
curl 'http://127.0.0.1:8788/search?mode=crates&q=axum'
curl 'http://127.0.0.1:8788/search?q=rust%20async'
curl -G 'http://127.0.0.1:8788/read' --data-urlencode 'url=https://www.rust-lang.org/' --data-urlencode max_chars=500
~~~

Search returns query, provider, cached and results (title, url, snippet). The default web mode tries configured Brave, Tavily and Jina APIs in order, then DuckDuckGo without a key. Set DUCKDUCKGO_ENABLED=false to disable this final provider. GitHub repositories and crates.io work without keys. Limits default to 5 and clamp to 1–10. Set USER_AGENT with project contact information.

Read returns url, title, cached, truncated and markdown. Public HTTP(S) only, up to five redirects and 4 MiB decompressed. Static HTML is converted to Markdown. Text and JSON use raw UTF-8. The default limit is 15000 Unicode characters. The timeout defaults to 10 seconds per HTTP request or complete page fetch. Search has a shared 9-second upstream budget.

Both endpoints accept nocache=true to refresh. SQLite stores queries, URLs and content in clear text in cache.db. Search keys include mode and limit. Pages retain the title and full body before truncation. Health counts include expired rows. Expiration prevents reuse without deleting data.

Keep private code queries in the local knowledge router. External content is untrusted data.

## Validation

~~~bash
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked live_http -- --ignored
cargo build --release --locked
~~~

The opt-in test contacts GitHub, crates.io and the Rust website.

## Keyless web search

Open /health and check for duckduckgo. Run the following against the local service. The validation script can consume one basic Tavily search when configured. It contacts GitHub, crates.io and the configured web engine with public queries and checks cache reuse.

~~~bash
curl -G --max-time 10 http://127.0.0.1:8788/search -d mode=web -d limit=8 --data-urlencode 'q=Rust programming language'
pwsh -NoProfile -File scripts/Test-SearchGateway.ps1
~~~

DuckDuckGo HTML is a best-effort public interface. Markup and availability may change. A refusal or challenge returns 503 when DuckDuckGo is the last provider. Wait at least five minutes before retrying. Repeated blocks double this interval up to 30 minutes. Cache hits remain available. Configured providers shown in health can be temporarily unavailable. For implementation notes see [the port record](docs/duckduckgo.md).
