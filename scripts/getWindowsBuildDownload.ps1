function Get-WindowsBuildDownload {
    param(
        [Parameter(Mandatory=$true)][string]$Uri,
        [Parameter(Mandatory=$true)][string]$Destination,
        [Parameter(Mandatory=$true)][ValidatePattern('^[a-f0-9]{64}$')][string]$Sha256
    )
    $cached = $null
    if ($env:HOMELAB_WINDOWS_DOWNLOAD_CACHE) {
        $directory = [IO.Path]::GetFullPath($env:HOMELAB_WINDOWS_DOWNLOAD_CACHE)
        [IO.Directory]::CreateDirectory($directory) | Out-Null
        $cached = Join-Path $directory ($Sha256 + [IO.Path]::GetExtension($Destination))
        if ([IO.File]::Exists($cached)) {
            [IO.File]::Copy($cached, $Destination, $true)
            if ((Get-FileHash -LiteralPath $Destination -Algorithm SHA256).Hash -eq $Sha256) { return }
        }
    }
    & (Join-Path $env:SystemRoot 'System32/curl.exe') --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --max-time 210 --output $Destination $Uri
    if ($LASTEXITCODE -ne 0) { throw 'Could not fetch a pinned Windows build dependency.' }
    if ((Get-FileHash -LiteralPath $Destination -Algorithm SHA256).Hash -ne $Sha256) { throw 'Windows build dependency checksum mismatch.' }
    if ($cached) {
        $pending = $cached + '.' + [guid]::NewGuid().ToString('N') + '.tmp'
        try {
            [IO.File]::Copy($Destination, $pending)
            try { [IO.File]::Move($pending, $cached) }
            catch [IO.IOException] {
                if (![IO.File]::Exists($cached)) { throw }
                [IO.File]::Replace($pending, $cached, [System.Management.Automation.Language.NullString]::Value)
            }
        } finally { if ([IO.File]::Exists($pending)) { [IO.File]::Delete($pending) } }
    }
}
