# Walks through every endpoint and prints status, key headers and body.
# Usage: .\scripts\demo.ps1   (reads API_KEYS from .env)
$ErrorActionPreference = 'Stop'
$base = 'http://127.0.0.1:8080'
$key = ((Get-Content "$PSScriptRoot\..\.env" | Where-Object { $_ -like 'API_KEYS=*' }) -replace '^API_KEYS=', '').Split(',')[0].Trim()

function Invoke-Api($title, $method, $path, $body = $null, $headers = @{}) {
    $h = @{ 'X-API-Key' = $key } + $headers
    $params = @{ Method = $method; Uri = "$base$path"; Headers = $h; UseBasicParsing = $true }
    if ($body) { $params.Body = ($body | ConvertTo-Json -Depth 5); $params.ContentType = 'application/json' }
    # Works on Windows PowerShell 5.1 (non-2xx throws) and PowerShell 7.
    try {
        $r = Invoke-WebRequest @params
        $status = [int]$r.StatusCode; $hdrs = $r.Headers; $content = $r.Content
    } catch {
        $resp = $_.Exception.Response
        if (-not $resp) { throw }
        $status = [int]$resp.StatusCode; $hdrs = $resp.Headers
        $content = if ($_.ErrorDetails.Message) { $_.ErrorDetails.Message } else { (New-Object System.IO.StreamReader($resp.GetResponseStream())).ReadToEnd() }
    }
    Write-Host "`n=== $title ===" -ForegroundColor Cyan
    Write-Host "$method $path -> $status" -ForegroundColor Yellow
    foreach ($n in 'Location', 'ETag', 'x-request-id', 'Content-Type') { if ($hdrs[$n]) { Write-Host "  ${n}: $($hdrs[$n])" } }
    if ($content) { Write-Host ($content | ConvertFrom-Json | ConvertTo-Json -Depth 6) }
    return [pscustomobject]@{ StatusCode = $status; Content = $content }
}

$sherlock = @{ name = 'Sherlock Holmes'; email = '  Sherlock@Example.com '; phone = '+44 20 7224 3688'
    address = @{ street = '221B Baker Street'; city = 'London'; state = 'Greater London'; postal_code = 'nw1 6xe'; country = 'UK' } }
$watson = @{ name = 'John Watson'; email = 'watson@example.com'; phone = '+44 20 7946 0001'
    address = @{ street = '221B Baker Street'; city = 'London'; state = ''; postal_code = 'NW1 6XE'; country = 'UK' } }

$r = Invoke-Api 'CREATE (normalizes email + postcode)' POST '/api/v1/users' $sherlock
$id = ($r.Content | ConvertFrom-Json).id
Invoke-Api 'CREATE second user' POST '/api/v1/users' $watson | Out-Null
Invoke-Api 'GET by id' GET "/api/v1/users/$id" | Out-Null
Invoke-Api 'LIST with search + paging' GET '/api/v1/users?search=holmes&page=1&page_size=5' | Out-Null
$sherlock.phone = '+44 20 7224 9999'
Invoke-Api 'UPDATE with If-Match "1"' PUT "/api/v1/users/$id" $sherlock @{ 'If-Match' = '"1"' } | Out-Null
Invoke-Api 'UPDATE with stale If-Match -> 412' PUT "/api/v1/users/$id" $sherlock @{ 'If-Match' = '"1"' } | Out-Null
Invoke-Api 'DUPLICATE email -> 409' POST '/api/v1/users' $watson | Out-Null
Invoke-Api 'VALIDATION errors -> 422' POST '/api/v1/users' @{ name = ''; email = 'nope'; phone = 'call me'
    address = @{ street = 'x'; city = ''; state = ''; postal_code = '1'; country = 'U' } } | Out-Null
$saved = $key; $key = 'wrong-key-wrong-key'
Invoke-Api 'NO/WRONG API KEY -> 401' GET '/api/v1/users' | Out-Null
$key = $saved
Invoke-Api 'DELETE' DELETE "/api/v1/users/$id" | Out-Null
Invoke-Api 'GET deleted -> 404' GET "/api/v1/users/$id" | Out-Null
Invoke-Api 'READINESS' GET '/health/ready' | Out-Null
