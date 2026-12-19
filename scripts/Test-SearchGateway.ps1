param([string]$BaseUrl='http://127.0.0.1:8788',[string]$Query='Rust programming language')
$ErrorActionPreference='Stop'
function Invoke-GatewaySearch([string]$Mode,[string]$Text,[string]$Refresh) {
    $q=[uri]::EscapeDataString($Text)
    $response=Invoke-RestMethod "$BaseUrl/search?mode=$Mode&q=$q&limit=8&nocache=$Refresh" -TimeoutSec 10
    if ($response.query -cne $Text -or !$response.provider -or $response.cached -isnot [bool] -or $response.results.Count -lt 1 -or $response.results.Count -gt 8) {throw "Invalid or empty response for $Mode"}
    foreach ($item in $response.results) {
        if (!$item.title -or $item.url -notmatch '^https?://' -or $item.snippet -isnot [string]) {throw "Invalid result for $Mode"}
    }
    return $response
}
$health=Invoke-RestMethod "$BaseUrl/health" -TimeoutSec 3
"Active providers: $($health.providers -join ', ')"
foreach ($mode in 'github','crates','web') {
    if ($mode -eq 'web' -and !($health.providers | Where-Object {$_ -in 'brave','tavily','jina','duckduckgo'})) {
        Write-Warning 'WEB BLOCKED: no web provider. Keep existing search engine.'
        exit 2
    }
    $term=if($mode -eq 'web'){$Query}else{'tokio'}
    $first=Invoke-GatewaySearch $mode $term 'true'
    $second=Invoke-GatewaySearch $mode $term 'false'
    if ($first.cached -or !$second.cached -or $first.results[0].url -cne $second.results[0].url) {throw "Cache mismatch for $mode"}
    "PASS $mode ($($first.provider)): $($first.results.Count) results, cache verified"
}
exit 0
