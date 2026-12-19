![Search Gateway — Rust and DuckDB](docs/search-gateway.svg)

# Search Gateway

Search the web, find GitHub repositories and look up Rust crates through one local HTTP API. Send a result URL to `/read` to get Markdown for a script, an AI agent or a research notebook.

**Start without API keys.** DuckDuckGo handles web queries out of the box. GitHub and crates.io work anonymously. One Rust binary manages requests and caches responses in an embedded DuckDB database.

[Quick start](#quick-start) · [API](#api) · [Providers](#providers-and-costs) · [Operations and testing](docs/operations.md)

## Quick start

Install Rust with rustup, a C++ compiler and CMake. The repository pins Rust 1.100.1. The first build compiles DuckDB and can take several minutes.

~~~bash
git clone https://github.com/laurentvv/web-search.git
cd web-search
cp -n .env.example .env
cargo run --release --locked
~~~

The example configuration binds to `127.0.0.1:8788`. Without a port setting the binary uses `8787`. Process variables override the working directory's `.env` file. Run one instance per writable cache directory.

In another terminal, try a search and repeat it to see `cached` change to `true`.

~~~bash
curl -G http://127.0.0.1:8788/search --data-urlencode 'q=Rust async book' -d limit=3
~~~

### Find a project and read its documentation

~~~bash
base=http://127.0.0.1:8788
curl "$base/search?mode=github&q=tokio&limit=1"
curl "$base/search?mode=crates&q=tokio&limit=1"
curl -G "$base/read" --data-urlencode 'url=https://docs.rs/tokio/' -d max_chars=500
~~~

All three search modes return the same fields. A shortened example follows.

~~~json
{
  "query": "tokio",
  "provider": "github",
  "cached": false,
  "results": [
    {
      "title": "tokio-rs/tokio",
      "url": "https://github.com/tokio-rs/tokio",
      "snippet": "A runtime for writing reliable asynchronous applications with Rust."
    }
  ]
}
~~~

## API

| GET endpoint | What it returns | Parameters |
| --- | --- | --- |
| `/search` | Ranked links with titles and snippets | Required `q`, optional `mode=web` (default), `github` or `crates`, and `limit` (1–10, default 5) |
| `/read` | URL, title, Markdown, cache and truncation flags | Required `url`, optional `max_chars` (default 15,000) |
| `/health` | Configured providers, cache backend and row counts | None |
| `/stats` | Cache hit rates, provider calls, errors and cooldowns since startup | None |

Use `domain=docs.rs` to restrict web results to that host and its subdomains. Add `max_age=3600` to either search or read requests to accept cache entries up to an hour old. The `Age` response header reports seconds. Use `nocache=true` to refresh a single entry.

The reader converts static HTML to Markdown and preserves text and JSON. It checks public HTTP(S) destinations on every redirect, follows up to five redirects and accepts up to 4 MiB decompressed. It does not execute JavaScript. The default fetch timeout is 10 seconds.

## Providers and costs

By default, the gateway tries configured web providers in order and stops at the first successful response. Failed providers enter a cooldown, normally five minutes.

| Order | Web provider | Configuration |
| --- | --- | --- |
| 1 | Brave Search | `BRAVE_API_KEY` |
| 2 | Tavily | `TAVILY_API_KEY` |
| 3 | Jina | `JINA_API_KEY` |
| 4 | DuckDuckGo | Enabled by default. Set `DUCKDUCKGO_ENABLED=false` to disable. |

**Leave all three web API keys unset to avoid paid searches.** A cache miss can use credits even with a single provider. For GitHub, `GITHUB_TOKEN` is optional. Set a descriptive `USER_AGENT` with project contact information for crates.io.

**Multi-provider search is opt-in.** Add `multi=true` to send the same web query to all configured engines in parallel. Each API can charge separately. The gateway combines ranked lists with reciprocal rank fusion and removes duplicate URLs. See [ranking and cooldowns](docs/operations.md#native-multi-provider-search).

DuckDuckGo's public HTML interface can change or refuse requests. A refusal can return HTTP 503. Check `/stats` before retrying. [DuckDuckGo implementation notes](docs/duckduckgo.md)

## Privacy and storage

Keep this unauthenticated API on loopback. Queries go to external providers and page requests go to the requested sites. Keep private material out of searches and treat results as untrusted input.

DuckDB stores queries, URLs and page content in plain text in `cache.duckdb`. Search results expire after 24 hours and pages after 72 hours by default. Expiration stops reuse but leaves rows on disk. The cache keeps full pages before applying `max_chars`.

See [configuration defaults](.env.example) and the [operations guide](docs/operations.md) for validation, SQLite migration, backups and Windows service deployment.
