# Search Gateway

Build with Rust 1.100.1 and a C compiler for bundled SQLite. Run the standalone executable from a writable directory. No Docker or external database required.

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

Search returns query, provider, cached and results (title, url, snippet). The default web mode requires at least one key for uncached queries. Brave, Tavily and Jina are tried in order on errors. GitHub repositories and crates.io work without keys. Limits default to 5 and clamp to 1–10. Set USER_AGENT with project contact information.

Read returns url, title, cached, truncated and markdown. Public HTTP(S) only, up to five redirects and 4 MiB decompressed. Static HTML is converted to Markdown. Text and JSON use raw UTF-8. The default limit is 15000 Unicode characters. The timeout defaults to 10 seconds per provider or complete page fetch.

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
