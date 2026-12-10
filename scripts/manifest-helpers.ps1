# Shared validation for the offline manifest gate and published ZIP reconciliation.
$manifestVersionPattern = '\A(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?\z'
$manifestShaPattern = '\A[0-9a-fA-F]{64}\z'
$manifestUtf8 = [Text.UTF8Encoding]::new($false, $true)

function Get-ManifestWorkspaceVersion([string]$CargoPath) {
    $cargo = Get-Content -LiteralPath $CargoPath -Raw
    $sections = [regex]::Matches($cargo, '(?m)^[ \t]*\[workspace\.metadata\.ruxcmd\][ \t]*(?:#[^\r\n]*)?\r?$\n(?<body>(?s:.*?))(?=^[ \t]*\[|\z)')
    if ($sections.Count -ne 1) { throw 'Expected one [workspace.metadata.ruxcmd] section in Cargo.toml.' }
    $versions = [regex]::Matches($sections[0].Groups['body'].Value, '(?m)^[ \t]*version[ \t]*=[ \t]*"(?<value>[^"]+)"[ \t]*(?:#[^\r\n]*)?\r?$')
    if ($versions.Count -ne 1 -or $versions[0].Groups['value'].Value -cnotmatch $manifestVersionPattern) {
        throw 'Cannot read a valid workspace version from [workspace.metadata.ruxcmd].'
    }
    $versions[0].Groups['value'].Value
}

function Get-ReleaseTagVersion([string]$ReleaseTag) {
    if (-not $ReleaseTag.StartsWith('v', [StringComparison]::Ordinal) -or $ReleaseTag.Substring(1) -cnotmatch $manifestVersionPattern) {
        throw "Expected a release tag such as v0.6.0, got '$ReleaseTag'."
    }
    $ReleaseTag.Substring(1)
}

function Resolve-PublishedReleaseRepository([string]$Repository) {
    if (-not $Repository) { $Repository = $env:GITHUB_REPOSITORY }
    if ($Repository -cnotmatch '\A[A-Za-z0-9][A-Za-z0-9-]*/[A-Za-z0-9_.-]+\z') {
        throw 'Specify the GitHub owner/repo with -Repository or GITHUB_REPOSITORY.'
    }
    $Repository
}

function Get-PublishedZipSha256([string]$ReleaseTag, [string]$Repository) {
    $version = Get-ReleaseTagVersion $ReleaseTag
    $Repository = Resolve-PublishedReleaseRepository $Repository
    $zip = "ruxcmd-$version-x86_64-pc-windows-msvc.zip"
    $PSNativeCommandUseErrorActionPreference = $false
    $json = @(gh release view $ReleaseTag --repo $Repository --json assets) -join "`n"
    if ($LASTEXITCODE -ne 0) { throw "gh release view failed for $ReleaseTag." }
    $release = ConvertFrom-Json -InputObject $json -AsHashtable
    $zipAssets = @($release['assets'] | Where-Object { $_ -and $_['name'] -ceq $zip -and $_['state'] -ceq 'uploaded' })
    if ($zipAssets.Count -ne 1) { throw "Published ZIP asset $zip is missing or ambiguous for $ReleaseTag." }
    $lines = @(gh release download $ReleaseTag --repo $Repository --pattern "$zip.sha256" --output -)
    if ($LASTEXITCODE -ne 0) { throw "gh release download failed for $ReleaseTag / $zip.sha256." }
    $pattern = '\A(?<hash>[0-9a-fA-F]{64}) [ *]' + [regex]::Escape($zip) + '\z'
    if ($lines.Count -ne 1 -or $lines[0] -cnotmatch $pattern) {
        throw "Invalid published sidecar $zip.sha256: expected one SHA256 line naming $zip exactly."
    }
    $Matches['hash'].ToLowerInvariant()
}

function Get-ValidatedPackagingManifests([string]$Root, [string]$Version, [switch]$AllowHashMismatch, [string]$Repository) {
    if (-not $Repository) { $Repository = 'wangdxnum1/RuxCmd' }
    $Repository = Resolve-PublishedReleaseRepository $Repository
    $zip = "ruxcmd-$Version-x86_64-pc-windows-msvc.zip"
    $url = "https://github.com/$Repository/releases/download/v$Version/$zip"
    $scoopPath = Join-Path $Root 'scripts/packaging/scoop/ruxcmd.json'
    $scoopText = $manifestUtf8.GetString([IO.File]::ReadAllBytes($scoopPath))
    $scoop = $scoopText.TrimStart([char]0xfeff) | ConvertFrom-Json -AsHashtable
    $architecture = $scoop.architecture.'64bit'
    if ($scoop.version -cne $Version) { throw "Scoop version '$($scoop.version)' != workspace '$Version'." }
    if ($architecture.url -cne $url) { throw "Scoop URL must be $url." }
    $scoopFields = [regex]::Matches($scoopText, '"hash"[ \t]*:[ \t]*"(?<value>[0-9a-fA-F]{64})"')
    if ($architecture.hash -isnot [string] -or $architecture.hash -cnotmatch $manifestShaPattern -or
        $scoopFields.Count -ne 1 -or $scoopFields[0].Groups['value'].Value -cne $architecture.hash) {
        throw 'Expected one unambiguous 64-hex Scoop hash.'
    }

    $wingetRoot = Join-Path $Root 'scripts/packaging/winget'
    $installerPath = Join-Path $wingetRoot 'wangdxnum1.RuxCmd.installer.yaml'
    foreach ($name in @('wangdxnum1.RuxCmd.yaml', 'wangdxnum1.RuxCmd.installer.yaml', 'wangdxnum1.RuxCmd.locale.en-US.yaml')) {
        $text = $manifestUtf8.GetString([IO.File]::ReadAllBytes((Join-Path $wingetRoot $name)))
        $versions = [regex]::Matches($text, '(?m)^PackageVersion:[ \t]*(?<value>[^\r\n]+)')
        if ($versions.Count -ne 1 -or $versions[0].Groups['value'].Value.Trim() -cne $Version) {
            throw "$name PackageVersion must be '$Version'."
        }
        if ($name -eq 'wangdxnum1.RuxCmd.installer.yaml') { $installerText = $text }
    }
    $urls = [regex]::Matches($installerText, '(?m)^[ \t]*(?:-[ \t]+)?InstallerUrl:[ \t]*(?<value>[^\r\n]+)')
    if ($urls.Count -ne 1 -or $urls[0].Groups['value'].Value.Trim() -cne $url) { throw "Winget InstallerUrl must be $url." }
    $wingetFields = [regex]::Matches($installerText, '(?m)^[ \t]*(?:-[ \t]+)?InstallerSha256:[ \t]*(?<value>[^\r\n]*)')
    if ($wingetFields.Count -ne 1 -or $wingetFields[0].Groups['value'].Value -cnotmatch $manifestShaPattern) {
        throw 'Expected one 64-hex Winget InstallerSha256.'
    }
    if (-not $AllowHashMismatch -and $wingetFields[0].Groups['value'].Value -ne $architecture.hash) {
        throw 'Winget InstallerSha256 differs from the Scoop hash.'
    }
    foreach ($readme in @('README.md', 'README-zh.md')) {
        if (-not (Get-Content -LiteralPath (Join-Path $Root $readme) -Raw).Contains($zip)) {
            throw "$readme download paths do not mention $zip."
        }
    }

    [pscustomobject]@{ Path = $scoopPath; Text = $scoopText; Hash = $scoopFields[0].Groups['value']; Uppercase = $false }
    [pscustomobject]@{ Path = $installerPath; Text = $installerText; Hash = $wingetFields[0].Groups['value']; Uppercase = $true }
}

function Set-PackagingManifestHashes($Manifests, [string]$Sha256) {
    if ($Sha256 -cnotmatch $manifestShaPattern) { throw 'The provided hash is not 64 hex characters.' }
    $changed = $false
    foreach ($manifest in $Manifests) {
        if ($manifest.Hash.Value -eq $Sha256) { continue }
        $hash = if ($manifest.Uppercase) { $Sha256.ToUpperInvariant() } else { $Sha256.ToLowerInvariant() }
        $updated = $manifest.Text.Remove($manifest.Hash.Index, $manifest.Hash.Length).Insert($manifest.Hash.Index, $hash)
        [IO.File]::WriteAllBytes($manifest.Path, $manifestUtf8.GetBytes($updated))
        $changed = $true
    }
    $changed
}
