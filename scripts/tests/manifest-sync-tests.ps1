$ErrorActionPreference = 'Stop'
$source = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$fixture = Join-Path $source 'target/test-tmp' "manifest sync $([guid]::NewGuid())"
$paths = @('scripts/packaging/scoop/ruxcmd.json', 'scripts/packaging/winget/wangdxnum1.RuxCmd.installer.yaml')
$hash = 'a' * 64
$old = 'b' * 64
$repo = 'wangdxnum1/RuxCmd'
$fixtureGh = @{ Tag = ''; ChecksumName = ''; Sidecar = ''; ExitCode = 0; Downloads = 0; MissingZip = $false }
$failures = [Collections.Generic.List[string]]::new()
$utf8 = [Text.UTF8Encoding]::new($false, $true)

function gh {
    if (($args[0..1] -join ' ') -ceq 'release view') {
        Assert-Equal ($args -join ' ') "release view $($fixtureGh.Tag) --repo $repo --json assets"
        $assets = @(@{ name = "$($fixtureGh.ChecksumName).sha256"; state = 'uploaded' })
        if (-not $fixtureGh.MissingZip) { $assets += @{ name = $fixtureGh.ChecksumName; state = 'uploaded' } }
        $global:LASTEXITCODE = 0
        ConvertTo-Json -InputObject @{ assets = $assets } -Compress
        return
    }
    $fixtureGh.Downloads++
    $global:LASTEXITCODE = $fixtureGh.ExitCode
    if (($args -join ' ') -cne "release download $($fixtureGh.Tag) --repo $repo --pattern $($fixtureGh.ChecksumName).sha256 --output -") {
        throw "unexpected gh arguments: [$args]; expected [release download $($fixtureGh.Tag) --repo $repo --pattern $($fixtureGh.ChecksumName).sha256 --output -]"
    }
    $fixtureGh.Sidecar
}
function Get-Bytes { ,([IO.File]::ReadAllBytes((Join-Path $fixture $args[0]))) }
function Get-Text { $utf8.GetString((Get-Bytes $args[0])) }
function Set-Text($path, $text) { [IO.File]::WriteAllBytes((Join-Path $fixture $path), $utf8.GetBytes($text)) }
function Assert-Equal($actual, $expected) {
    if ($actual -cne $expected -or @($actual).Count -ne 1) { throw "Expected '$expected', got '$actual'." }
}
function Get-Snapshot { ($paths | ForEach-Object { [Convert]::ToBase64String((Get-Bytes $_)) }) -join ':' }
function Assert-Fails([scriptblock]$body, [string]$message) {
    try { & $body | Out-Null } catch {
        if ($_ -notmatch $message) { throw "Expected failure matching '$message', got: $_" }
        return
    }
    throw "Expected failure matching '$message'."
}
function Invoke-Sync { & ./scripts/sync-manifest-hash.ps1 -ReleaseTag $fixtureGh.Tag -Repository $repo }
function Assert-UnchangedFailure([string]$message, [int]$expectedDownloads = 0) {
    $before = Get-Snapshot
    Assert-Fails { Invoke-Sync } $message
    Assert-Equal (Get-Snapshot) $before
    Assert-Equal $fixtureGh.Downloads $expectedDownloads
}
function Test-Case([string]$name, [scriptblock]$body) {
    foreach ($path in @('Cargo.toml','README.md','README-zh.md') + $paths + @(
        'scripts/packaging/winget/wangdxnum1.RuxCmd.yaml', 'scripts/packaging/winget/wangdxnum1.RuxCmd.locale.en-US.yaml'
    )) { Copy-Item -LiteralPath (Join-Path $source $path) -Destination (Join-Path $fixture $path) }
    # Normalize version and hashes independently of the current release in main.
    $version = [regex]::Match((Get-Text 'Cargo.toml'), '(?m)^\[workspace\.metadata\.ruxcmd\]\r?\nversion = "([^"]+)"').Groups[1].Value
    if (-not $version) { throw 'Fixture source no longer has the expected Cargo layout.' }
    foreach ($path in @('Cargo.toml','README.md','README-zh.md') + $paths + @(
        'scripts/packaging/winget/wangdxnum1.RuxCmd.yaml', 'scripts/packaging/winget/wangdxnum1.RuxCmd.locale.en-US.yaml'
    )) { Set-Text $path ((Get-Text $path).Replace($version, '0.6.0')) }
    Set-Text $paths[0] ((Get-Text $paths[0]) -creplace '("hash":\s*")[0-9a-fA-F]{64}', ('${1}' + $hash))
    Set-Text $paths[1] ((Get-Text $paths[1]) -creplace '(InstallerSha256: )[0-9a-fA-F]{64}', ('${1}' + $hash.ToUpperInvariant()))
    $fixtureGh.Tag = 'v0.6.0'
    $fixtureGh.ChecksumName = 'ruxcmd-0.6.0-x86_64-pc-windows-msvc.zip'
    $fixtureGh.Sidecar = "$hash  $($fixtureGh.ChecksumName)"
    $fixtureGh.ExitCode = $fixtureGh.Downloads = 0
    $fixtureGh.MissingZip = $false
    try { & $body; Write-Host "PASS $name" } catch { $failures.Add("$name`: $_") }
}

New-Item -ItemType Directory -Path (Join-Path $fixture 'scripts') -Force | Out-Null
try {
    Copy-Item -LiteralPath (Join-Path $source 'scripts/packaging') -Destination (Join-Path $fixture 'scripts') -Recurse
    foreach ($name in @('check-manifests.ps1', 'sync-manifest-hash.ps1', 'manifest-helpers.ps1')) {
        $path = Join-Path $source 'scripts' $name
        if (Test-Path -LiteralPath $path) { Copy-Item -LiteralPath $path -Destination (Join-Path $fixture 'scripts') }
    }
    Push-Location -LiteralPath $fixture
    try {
        Test-Case 'matching hashes leave bytes and timestamps untouched' {
            $before = Get-Snapshot
            $item = Get-Item -LiteralPath $paths[0]
            $item.LastWriteTimeUtc = [datetime]::new(2020, 1, 1)
            Assert-Equal (Invoke-Sync) verified
            Assert-Equal (Get-Snapshot) $before
            Assert-Equal (Get-Item -LiteralPath $paths[0]).LastWriteTimeUtc ([datetime]::new(2020, 1, 1))
            Assert-Equal $fixtureGh.Downloads 1
        }
        foreach ($part in @('both', 'scoop', 'winget')) {
            Test-Case "repairs $part, preserving all other bytes" {
                Set-Text $paths[0] ("$([char]0xfeff)" + (Get-Text $paths[0]).Replace('"hash": ', '"hash":   '))
                Set-Text $paths[1] (((Get-Text $paths[1]) -replace '(?<!\r)\n', "`r`n").Replace('InstallerSha256: ', 'InstallerSha256:   '))
                $before = Get-Snapshot
                if ($part -ne 'winget') { Set-Text $paths[0] ((Get-Text $paths[0]).Replace($hash, $old)) }
                if ($part -ne 'scoop') { Set-Text $paths[1] ((Get-Text $paths[1]).Replace($hash.ToUpperInvariant(), $old.ToUpperInvariant())) }
                if ($part -ne 'both') { Assert-Fails { & ./scripts/check-manifests.ps1 } 'differs|failure|problem' }
                Assert-Equal (Invoke-Sync) changed
                Assert-Equal (Get-Snapshot) $before
                Assert-Equal (Invoke-Sync) verified
                Assert-Equal (Get-Snapshot) $before
            }
        }
        Test-Case 'stale tag stops before obtaining checksum' {
            $fixtureGh.Tag = 'v0.5.25'
            Assert-UnchangedFailure 'tag|workspace'
        }
        Test-Case 'wrong winget version stops before obtaining checksum' {
            Set-Text $paths[1] ((Get-Text $paths[1]).Replace('PackageVersion: 0.6.0', 'PackageVersion: 0.5.25'))
            Assert-UnchangedFailure 'problem|version'
        }
        Test-Case 'winget URL must point to the requested tag' {
            Set-Text $paths[1] ((Get-Text $paths[1]).Replace('/download/v0.6.0/', '/download/v0.5.25/'))
            Assert-UnchangedFailure 'problem|URL'
        }
        Test-Case 'malformed second hash protects explicit hash sync from partial writes' {
            Set-Text $paths[1] ((Get-Text $paths[1]).Replace($hash.ToUpperInvariant(), ($hash.ToUpperInvariant() + 'F')))
            $before = Get-Snapshot
            Assert-Fails { & ./scripts/sync-manifest-hash.ps1 -ZipSha256 $old } 'InstallerSha256'
            Assert-Equal (Get-Snapshot) $before
        }
        Test-Case 'strict checker refuses to relax published verification' {
            Assert-Fails { & ./scripts/check-manifests.ps1 -ReleaseTag $fixtureGh.Tag -AllowHashMismatch } 'AllowHashMismatch'
            Assert-Equal $fixtureGh.Downloads 0
        }
        Test-Case 'a valid sidecar without the uploaded ZIP cannot verify' {
            $fixtureGh.MissingZip = $true
            Assert-UnchangedFailure 'ZIP asset.*missing'
        }
        Test-Case 'nonzero gh exit defeats even a plausible checksum' {
            $fixtureGh.ExitCode = 1
            Assert-UnchangedFailure 'gh release download failed' 1
        }
        foreach ($value in @("$hash  other.zip", @("$hash  ruxcmd-0.6.0-x86_64-pc-windows-msvc.zip", 'extra'), 'not-a-hash', "$hash  ruxcmd-0.6.0-x86_64-pc-windows-msvc.zip ", '')) {
            Test-Case 'malformed sidecar cannot change either manifest' {
                $fixtureGh.Sidecar = $value
                Assert-UnchangedFailure 'sidecar|checksum' 1
            }
        }
        Test-Case 'prerelease version comes from the exact Cargo metadata section' {
            $version = '0.6.1-rc.1'
            $fixtureGh.Tag = "v$version"
            $fixtureGh.ChecksumName = "ruxcmd-$version-x86_64-pc-windows-msvc.zip"
            $fixtureGh.Sidecar = "$hash *$($fixtureGh.ChecksumName)"
            foreach ($path in @('Cargo.toml','README.md','README-zh.md') + $paths + @(
                'scripts/packaging/winget/wangdxnum1.RuxCmd.yaml', 'scripts/packaging/winget/wangdxnum1.RuxCmd.locale.en-US.yaml'
            )) { Set-Text $path ((Get-Text $path).Replace('0.6.0', $version)) }
            Set-Text 'Cargo.toml' ("[package]`nversion = `"9.8.7`"`n`n" + (Get-Text 'Cargo.toml'))
            Assert-Equal (Invoke-Sync) verified
            & ./scripts/check-manifests.ps1 -ReleaseTag $fixtureGh.Tag -Repository $repo
            Assert-Equal $fixtureGh.Downloads 2
        }
    } finally { Pop-Location }
} finally { Remove-Item -LiteralPath $fixture -Recurse -Force }
if ($failures.Count) { throw ($failures -join "`n") }
Write-Host 'Manifest sync tests passed.'
