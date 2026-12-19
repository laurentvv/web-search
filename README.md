# Search Gateway

Build with Rust 1.100.1 and native build tools (C++ compiler and CMake for embedded DuckDB, the legacy SQLite importer and TLS). Run the standalone executable from a writable directory. No Docker or external database required.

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

Both endpoints accept nocache=true to refresh. DuckDB stores queries, URLs and content in clear text in cache.duckdb. Search keys include mode and limit. Pages retain the title and full body before truncation. Health counts include expired rows. Expiration prevents reuse without deleting data.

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

## Cache migration

Start the executable in the same working directory as the previous gateway. One process owns the DuckDB file. On first startup with cache.db present, the gateway opens SQLite read-only and imports both tables in a single DuckDB transaction. It keeps existing DuckDB keys, copies timestamps without refreshing expired entries and records a migration marker only on success. A failure rolls back the import and stops startup. Fix the source problem before restarting. No DuckDB extension download is required.

The old cache.db remains untouched for rollback. An older binary can read that snapshot but cannot see new DuckDB entries. Stop the service before copying live database files, including any associated WAL. The separate project state ledger is unrelated. Health reports cache_backend as duckdb. The engine is configured with two threads and a 128 MB buffer memory limit. This setting does not cap total process memory.

Bundled C++ compilation can take several minutes on first build. Use the same profile for local validation and release builds to reuse native artifacts.

## Native multi-provider search

Use `multi=true` on web searches to call all configured providers concurrently within an eight-second upstream budget. Each configured API can consume a credit and receives the public query. The default remains sequential fallback. The provider field joins responding engine names with +. Reciprocal rank fusion sums one vote per engine per URL (1 divided by 60 plus its one-based rank). Fragments are ignored and equal scores retain first appearance. No SearXNG installation or remote instance is involved.

Scope web queries with `domain=babelio.com`. This adds a site filter and checks exact hosts and subdomains in the results. Filtering runs before the fused result limit. Scoped queries and multi-provider queries use independent cache keys. On /search and /read, Age reports cache age in seconds. Use max_age in seconds to shorten the configured TTL for one request. max_age=0 and nocache=true both refresh the exact entry on success. A failure leaves the previous cached response intact. Negative max_age returns 400 without contacting providers. A DNS failure on a live read returns 502 with a dedicated resolution error.

GET /stats reports request and cache-hit counts, hit fractions, provider calls, errors, skipped attempts and remaining cooldown seconds since process start. It never includes search terms. The default cooldown after provider failure is 300 seconds. DuckDuckGo refusals additionally use the engine-specific backoff. Lite is a second layout of the same provider. HTML and JSON examples in tests/fixtures guard parsing, and live tests remain necessary to detect upstream changes.

The reader prefers French content and validates public destinations on each redirect. The standalone reader does not bypass HTTP refusals or run browser JavaScript. For explicitly requested dynamic page rendering use the separate AIFeeder browser mode on trusted public pages.

## Windows service deployment

The local SearchGateway service uses WinSW 2.15.0 with a dedicated virtual account, a delayed automatic start and recovery after 15, 60 and 120 seconds. It runs from the repository root and serves loopback port 8788. Keep the environment file readable by the service account and allow DuckDB to create its WAL. Stop the service before replacing the executable or making a consistent offline cache backup. After starting, verify /health, /stats and a cached read. Avoid running a second copy against the same database.
