param([Parameter(Mandatory=$true)][string]$Destination,[Parameter(Mandatory=$true)][string]$Scratch)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$settings = (Get-Content -LiteralPath (Join-Path $PSScriptRoot '../package.json') -Raw | ConvertFrom-Json).config.windows
$pin = $settings.browserRuntime
if ($pin.version -notmatch '^\d+\.\d+\.\d+\.\d+$' -or $pin.sha256 -notmatch '^[a-f0-9]{64}$' -or
    $pin.url -notmatch '^https://msedge\.sf\.dl\.delivery\.mp\.microsoft\.com/filestreamingservice/files/[a-f0-9-]+/Microsoft\.WebView2\.FixedVersionRuntime\.[\d.]+\.x64\.cab$') { throw 'Invalid browser engine pin.' }
$cab = Join-Path $Scratch 'fixed-webview2.cab'
$engine = Join-Path $Scratch ('Microsoft.WebView2.FixedVersionRuntime.' + $pin.version + '.x64')
$target = Join-Path $Destination 'browser-runtime'
& (Join-Path $env:SystemRoot 'System32/curl.exe') --fail --silent --show-error --max-time 210 --output $cab $pin.url
if ($LASTEXITCODE -ne 0) { throw 'Could not fetch the pinned browser engine from Microsoft.' }
if ((Get-FileHash -LiteralPath $cab -Algorithm SHA256).Hash.ToLowerInvariant() -ne $pin.sha256) { throw 'Browser engine CAB checksum mismatch.' }
$signature = Get-AuthenticodeSignature -LiteralPath $cab
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -ne $settings.webview2.publisher) { throw 'Browser engine CAB publisher mismatch.' }
& (Join-Path $env:SystemRoot 'system32/expand.exe') '-F:*' $cab $Scratch | Out-Null
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath (Join-Path $engine 'msedgewebview2.exe') -PathType Leaf)) { throw 'Could not unpack the fixed browser engine.' }
if (Test-Path -LiteralPath $target) { throw 'Browser engine build output must be fresh.' }
Move-Item -LiteralPath $engine -Destination $target
