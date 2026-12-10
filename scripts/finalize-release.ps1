#Requires -Version 7.0
# Reconcile an existing release with main; never upload assets or update main.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$ReleaseTag,
    [Parameter(Mandatory)] [string]$Repository,
    [switch]$VerifyOnly
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
. (Join-Path $PSScriptRoot 'manifest-helpers.ps1')

$root = Split-Path $PSScriptRoot -Parent
$version = Get-ReleaseTagVersion $ReleaseTag
$Repository = Resolve-PublishedReleaseRepository $Repository
$repoUrl = "https://github.com/$Repository"
$branch = "release-manifests/$ReleaseTag"
$branchRef = "refs/heads/$branch"
$mainRef = 'refs/heads/main'
$paths = @('scripts/packaging/scoop/ruxcmd.json', 'scripts/packaging/winget/wangdxnum1.RuxCmd.installer.yaml')
$snapshotPaths = $paths + @('Cargo.toml', 'README.md', 'README-zh.md', 'scripts/packaging/winget/wangdxnum1.RuxCmd.yaml', 'scripts/packaging/winget/wangdxnum1.RuxCmd.locale.en-US.yaml')
$pullsApi = "repos/$Repository/pulls"
$owner = $Repository.Split('/')[0]

function Invoke-ReleaseGit {
    # Quote '--' at call sites; PowerShell otherwise consumes it before splatting.
    $result = @(git -C $root @args)
    if ($LASTEXITCODE -ne 0) { throw "Git $($args[0]) failed (exit $LASTEXITCODE)." }
    $result
}

function Get-ReleaseRemoteRef([string]$Ref) {
    $lines = @(Invoke-ReleaseGit ls-remote --refs origin $Ref)
    if ($lines.Count -eq 0) { return }
    if ($lines.Count -ne 1 -or $lines[0] -cnotmatch ('\A([0-9a-f]{40})\t' + [regex]::Escape($Ref) + '\z')) {
        throw "Unexpected remote response for $Ref."
    }
    $Matches[1]
}

function Assert-ReleaseMain([string]$PrUrl) {
    if ((Get-ReleaseRemoteRef $mainRef) -cne $base) {
        $hint = if ($PrUrl) { " Check $PrUrl before merging." } else { '' }
        throw "Remote main moved or differs from this checkout. Retry from a fresh main checkout.$hint"
    }
}

function Assert-ReleasePullRequest($Pr, [string]$Commit) {
    if ($Pr.state -cne 'open' -or $Pr.base.ref -cne 'main' -or $Pr.base.repo.full_name -ine $Repository -or
        $Pr.head.repo.full_name -ine $Repository -or $Pr.head.ref -cne $branch -or $Pr.head.sha -cne $Commit -or
        $Pr.html_url -inotmatch ('\A' + [regex]::Escape($repoUrl) + '/pull/[1-9][0-9]*\z')) {
        throw "Existing or returned PR does not match $Repository $branch -> main at $Commit. Inspect it manually."
    }
}

function Get-ReleasePullRequests {
    $json = @(gh api --method GET $pullsApi -f state=open -f "head=${owner}:$branch") -join "`n"
    if ($LASTEXITCODE -ne 0) { throw "Failed to list recovery PRs for $branch." }
    if ($json -notmatch '^\s*\[') { throw 'Expected a GitHub pull request list.' }
    ConvertFrom-Json -InputObject $json -AsHashtable
}

function Export-ManifestSnapshot([string]$Revision, [string]$Snapshot) {
    $entries = @(Invoke-ReleaseGit ls-tree -r $Revision '--' @snapshotPaths)
    $objects = @{}
    foreach ($entry in $entries) {
        if ($entry -cnotmatch '\A100(?:644|755) blob ([0-9a-f]{40})\t(.+)\z' -or $Matches[2] -cnotin $snapshotPaths) {
            throw "Unexpected manifest snapshot entry: $entry."
        }
        $objects.Add($Matches[2], $Matches[1])
    }
    if ($objects.Count -ne $snapshotPaths.Count) { throw "Manifest snapshot is incomplete at $Revision." }
    # ZIP keeps this byte-safe on all PowerShell 7 versions. Disable platform
    # newline conversion, then check for any other archive transforms below.
    $archive = Join-Path $Snapshot 'snapshot.zip'
    Invoke-ReleaseGit -c core.autocrlf=false -c core.eol=lf archive --format=zip "--output=$archive" $Revision '--' @snapshotPaths
    [IO.Compression.ZipFile]::ExtractToDirectory($archive, $Snapshot)
    $files = @($snapshotPaths | ForEach-Object { Join-Path $Snapshot $_ })
    $blobs = @(Invoke-ReleaseGit hash-object --no-filters '--' @files)
    for ($i = 0; $i -lt $snapshotPaths.Count; $i++) {
        if ($blobs[$i] -cne $objects[$snapshotPaths[$i]]) { throw "Unexpected bytes in manifest snapshot: $($snapshotPaths[$i])." }
    }
}

function New-ManifestTree([string]$Parent, [string]$Snapshot) {
    $savedIndex = $env:GIT_INDEX_FILE
    try {
        $env:GIT_INDEX_FILE = Join-Path $Snapshot 'recovery.index'
        Invoke-ReleaseGit read-tree $Parent
        foreach ($path in $paths) {
            $entry = Invoke-ReleaseGit ls-tree $Parent '--' $path
            if ($entry -cnotmatch ('\A(100644|100755) blob [0-9a-f]{40}\t' + [regex]::Escape($path) + '\z')) {
                throw "Not a regular tracked manifest: $path."
            }
            $mode = $Matches[1]
            $blob = Invoke-ReleaseGit hash-object -w --no-filters '--' (Join-Path $Snapshot $path)
            Invoke-ReleaseGit update-index --cacheinfo "$mode,$blob,$path"
        }
        Invoke-ReleaseGit write-tree
    } finally { $env:GIT_INDEX_FILE = $savedIndex }
}

if ((Invoke-ReleaseGit symbolic-ref HEAD) -cne $mainRef) { throw 'Release finalization requires a main checkout.' }
if (@(Invoke-ReleaseGit --no-optional-locks status --porcelain --untracked-files=all).Count -ne 0) { throw 'Release finalization requires a clean checkout.' }
$origin = Invoke-ReleaseGit config --local --get remote.origin.url
if ($origin -ine $repoUrl -and $origin -ine "$repoUrl.git") { throw "origin must point to $repoUrl." }
$pushUrls = @(git -C $root config --local --get-all remote.origin.pushurl)
if ($LASTEXITCODE -notin @(0, 1) -or @($pushUrls | Where-Object { $_ -ine $repoUrl -and $_ -ine "$repoUrl.git" }).Count) {
    throw "origin push URL must point to $repoUrl."
}
$base = Invoke-ReleaseGit rev-parse --verify HEAD
Assert-ReleaseMain

$snapshot = Join-Path ([IO.Path]::GetTempPath()) "ruxcmd-finalize-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $snapshot | Out-Null
try {
    Export-ManifestSnapshot $base $snapshot
    $workspaceVersion = Get-ManifestWorkspaceVersion (Join-Path $snapshot 'Cargo.toml')
    if ($version -cne $workspaceVersion) { throw "Release tag '$ReleaseTag' does not match workspace '$workspaceVersion'." }
    $manifests = @(Get-ValidatedPackagingManifests $snapshot $version -AllowHashMismatch -Repository $Repository)
    $hash = Get-PublishedZipSha256 $ReleaseTag $Repository
    Assert-ReleaseMain
    if (@($manifests | Where-Object { $_.Hash.Value -ne $hash }).Count -eq 0) {
        'verified'
        return
    }
    if ($VerifyOnly) {
        'needs-sync'
        return
    }

    if (-not (Set-PackagingManifestHashes $manifests $hash)) { throw 'Expected a manifest hash change after verification.' }
    $verified = @(Get-ValidatedPackagingManifests $snapshot $version -Repository $Repository)
    if ($verified[0].Hash.Value -ne $hash) { throw 'Manifest hashes do not match the intended checksum.' }

    $current = Get-ReleaseRemoteRef $branchRef
    if ($current) {
        Invoke-ReleaseGit fetch --no-tags origin $branchRef | Out-Host
        $fetched = Invoke-ReleaseGit rev-parse --verify FETCH_HEAD
        $parents = (Invoke-ReleaseGit rev-list --parents -n 1 $fetched) -split ' '
        if ($fetched -cne $current -or $parents.Count -ne 2) {
            throw "Recovery branch $branch must be a single matching commit. Inspect it manually."
        }
        $parent = $parents[1]
        git -C $root merge-base --is-ancestor $parent $base
        if ($LASTEXITCODE -ne 0) { throw "Recovery branch $branch is not based on main history. Inspect it manually." }
        $parentManifests = (Invoke-ReleaseGit ls-tree $parent '--' @paths) -join "`n"
        $baseManifests = (Invoke-ReleaseGit ls-tree $base '--' @paths) -join "`n"
        if ($parentManifests -cne $baseManifests) {
            throw "Recovery branch $branch does not share the same manifest baseline with main. Inspect it manually."
        }
        # Identical input blobs/modes prove this exact patch also applies to current main.
        $tree = New-ManifestTree $parent $snapshot
        if ((Invoke-ReleaseGit show -s --format=%T $current) -cne $tree) {
            throw "Recovery branch $branch does not match the expected checksum-only tree. Inspect it manually."
        }
        $commit = $current
    } else {
        $tree = New-ManifestTree $base $snapshot
        $commit = Invoke-ReleaseGit -c user.name=ruxcmd-release-bot -c user.email=noreply@github.com commit-tree $tree -p $base -m "chore(packaging): sync hashes for $ReleaseTag"
    }

    $prs = @(Get-ReleasePullRequests)
    if ($prs.Count -gt 1) { throw "Multiple open PRs use $branch; inspect them manually." }
    if ($prs.Count) { Assert-ReleasePullRequest $prs[0] $commit }

    Assert-ReleaseMain
    if (-not $current) {
        # Compare-and-swap against a nonexistent ref. Never update an existing branch.
        Invoke-ReleaseGit push "--force-with-lease=${branchRef}:" origin "${commit}:$branchRef" | Out-Host
    }
    if ((Get-ReleaseRemoteRef $branchRef) -cne $commit) { throw "Recovery branch $branch moved; retry from a fresh main checkout." }
    Assert-ReleaseMain
    if ($prs.Count) {
        $pr = $prs[0]
    } else {
        $json = @(gh api --method POST $pullsApi -f base=main -f "head=$branch" -f "title=chore(packaging): sync hashes for $ReleaseTag" -f 'body=Updates only the packaging SHA256 fields to match the published ZIP checksum. Merge through the normal main checks, then rerun Finalize release.') -join "`n"
        if ($LASTEXITCODE -ne 0) { throw "Failed to create recovery PR for $branch. Retry to reuse the published branch." }
        $pr = ConvertFrom-Json -InputObject $json -AsHashtable
        Assert-ReleasePullRequest $pr $commit
        if ($pr.base.sha -cne $base) { throw "Remote main moved during PR creation. Check $($pr.html_url) before merging and retry from fresh main." }
    }
    $open = @(Get-ReleasePullRequests)
    if ($open.Count -ne 1 -or $open[0].html_url -cne $pr.html_url) {
        throw "Could not confirm the recovery PR is still open: $($pr.html_url)."
    }
    Assert-ReleasePullRequest $open[0] $commit
    if ((Get-ReleaseRemoteRef $branchRef) -cne $commit) { throw "Recovery branch $branch moved; check $($pr.html_url) before merging." }
    Assert-ReleaseMain $pr.html_url
    'pending-pr'
    $pr.html_url
} finally { Remove-Item -LiteralPath $snapshot -Recurse -Force }
