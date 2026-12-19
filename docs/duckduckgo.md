# DuckDuckGo port

Source reference is websearch-py at 94b585bbc4a52d651e6d8b6fe94cd6d04235b6ef. See [DuckDuckGo non-JavaScript search](https://duckduckgo.com/duckduckgo-help-pages/features/non-javascript) and [scraper 0.24.0](https://docs.rs/scraper/0.24.0/scraper/).

| Python behavior | Rust implementation and tests |
|---|---|
| DuckDuckGoEngine.search and Lite fallback | Provider.search, HTML GET followed by Lite GET only on transport failure or unrecognized markup |
| HTML parser and clean_url | parse and destination, duckduckgo_html_parsing |
| Lite parser and sponsored rows | parse, duckduckgo_lite_skips_advertisements |
| HTTP 202, 403, 429 and anomaly pages at either endpoint | status and parse, duckduckgo_refusals_stop_both_endpoints |
| Empty HTML, empty Lite and unknown layout | genuine_empty_and_unknown_are_distinct |
| EngineHealth | Rest, cooldown_doubles_and_caps |

The gateway uses its existing HTTP client and response schema. It sends a single GET per attempted layout and omits the original POST retry and standalone Lite engine. Titles and snippets use normalized whitespace. The URL key excludes fragments to deduplicate in page order. Lite snippets come from the next row to avoid shifting ad text onto organic links. Genuine empty results are successful empty arrays. An unrecognized final layout is an upstream error. A challenge stops the search without trying another layout. The single process serializes DuckDuckGo requests. No cookies, proxy rotation or challenge solving are required.

Verification on Windows with Rust 1.100.1 included offline cargo tests, the opt-in live_http test and a live French HTTP query with limit 8 and no API keys. The response contained eight distinct URLs, then an identical cache hit. Live Lite, Brave and Jina were not tested. With a configured Tavily key, the validation script returned eight results and a cache hit in each mode (github, crates and web via Tavily).
