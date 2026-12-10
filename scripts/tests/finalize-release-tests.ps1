$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$source = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$fixtureRoot = Join-Path $source 'target/test-tmp' "finalize release $([guid]::NewGuid())"
$fixtureRepo = 'wangdxnum1/RuxCmd'
$tag = 'v0.6.0'
$recovery = 'release-manifests/v0.6.0'
$zip = 'ruxcmd-0.6.0-x86_64-pc-windows-msvc.zip'
$paths = @('scripts/packaging/scoop/ruxcmd.json', 'scripts/packaging/winget/wangdxnum1.RuxCmd.installer.yaml')
$fixtureOrigin = "https://github.com/$fixtureRepo"
$prUrl = "$fixtureOrigin/pull/123"
$hash = 'a' * 64
$state = @{}

function Git-Test {
    $output = @(git @args)
    if ($LASTEXITCODE -ne 0) { throw "Fixture Git failed: $args" }
    $output
}
function Assert-Equal($actual, $expected) {
    if (($actual -join "`n") -cne ($expected -join "`n")) { throw "Expected '$expected', got '$actual'." }
}
function Assert-Fails([scriptblock]$body, [string]$message) {
    try { & $body | Out-Null } catch {
        if ($_ -notmatch $message) { throw "Expected failure matching '$message', got: $_" }
        return
    }
    throw "Expected failure matching '$message'."
}
function Get-RemoteRef([string]$branch) { Git-Test -C $state.Remote for-each-ref '--format=%(objectname)' "refs/heads/$branch" }
function Get-RemoteBranches { Git-Test -C $state.Remote for-each-ref '--format=%(refname:short)' refs/heads/ }
function Advance-UnrelatedMain {
    [IO.File]::AppendAllText((Join-Path $state.Seed 'README.md'), "`nAn unrelated documentation change.`n")
    Git-Test -C $state.Seed add README.md
    Git-Test -C $state.Seed commit -qm 'Advance main without changing the release'
    Git-Test -C $state.Seed push -q origin main
}
function gh {
    $verb = $args[0..1] -join ' '
    if ($verb -ceq 'release view') {
        Assert-Equal ($args -join ' ') "release view $tag --repo $fixtureRepo --json assets"
        $global:LASTEXITCODE = 0
        ConvertTo-Json -InputObject @{ assets = @(@{ name = $zip; state = 'uploaded' }) } -Compress
    } elseif ($verb -ceq 'release download') {
        Assert-Equal ($args -join ' ') "release download $tag --repo $fixtureRepo --pattern $zip.sha256 --output -"
        if ($state.AdvanceMain) {
            Git-Test -C $state.Seed commit --allow-empty -m 'Advance main after preflight' | Out-Null
            Git-Test -C $state.Seed push -q origin main
            $state.AdvanceMain = $false
        }
        if ($state.DirtyCheckout) {
            [IO.File]::AppendAllText((Join-Path $state.DirtyCheckout 'README.md'), "`nDo not commit this.`n")
            Git-Test -C $state.DirtyCheckout add README.md
            $file = Join-Path $state.DirtyCheckout $paths[0]
            [IO.File]::WriteAllText($file, [IO.File]::ReadAllText($file).Replace('"description":', '"description" :'))
        }
        $global:LASTEXITCODE = 0
        "$($state.Hash)  $zip"
    } elseif ($verb -ceq 'api --method') {
        if ($args[2] -ceq 'GET') {
            Assert-Equal ($args -join ' ') "api --method GET repos/$fixtureRepo/pulls -f state=open -f head=wangdxnum1:$recovery"
            $global:LASTEXITCODE = 0
            ConvertTo-Json -InputObject @($state.Prs) -Depth 6 -Compress
            if ($state.CloseAfterList) { $state.Prs = @() }
        } elseif ($args[2] -ceq 'POST') {
            Assert-Equal $args[3] "repos/$fixtureRepo/pulls"
            if ($args -cnotcontains 'base=main' -or $args -cnotcontains "head=$recovery") { throw "Unexpected PR request: $args" }
            $state.Creates++
            if ($state.FailCreate) { $global:LASTEXITCODE = 1; return }
            if ($state.AdvanceMainOnCreate) { Advance-UnrelatedMain }
            $state.Prs = @(@{
                state = 'open'; html_url = $prUrl
                base = @{ ref = 'main'; sha = (Get-RemoteRef main); repo = @{ full_name = $fixtureRepo } }
                head = @{ sha = (Get-RemoteRef $recovery); ref = $recovery; repo = @{ full_name = $fixtureRepo } }
            })
            $global:LASTEXITCODE = 0
            ConvertTo-Json -InputObject $state.Prs[0] -Depth 6 -Compress
        } else { throw "Unexpected Pull Requests API method: $args" }
    } else { throw "Unexpected gh operation: $args" }
}
function New-Checkout([string]$path) {
    Git-Test clone -q $state.Remote $path
    Git-Test -C $path remote set-url origin "$fixtureOrigin.git"
    Git-Test -C $path config --local "url.$($state.Remote).insteadOf" "$fixtureOrigin.git"
}
function Invoke-Finalization([string]$path, [switch]$VerifyOnly, [string]$ReleaseTag = $tag) {
    Push-Location -LiteralPath $path
    try { & ./scripts/finalize-release.ps1 -Repository $fixtureRepo -ReleaseTag $ReleaseTag -VerifyOnly:$VerifyOnly }
    finally { Pop-Location }
}
function Invoke-Case([string]$name, [scriptblock]$test) {
    $caseRoot = Join-Path $fixtureRoot ([guid]::NewGuid().ToString('N'))
    $state.Clear()
    $state.Remote = Join-Path $caseRoot 'origin.git'
    $state.Seed = Join-Path $caseRoot 'seed'
    $state.Hash = $hash
    $state.Creates = 0
    $state.Prs = @()
    $state.AdvanceMain = $false
    $state.AdvanceMainOnCreate = $false
    $state.CloseAfterList = $false
    $state.DirtyCheckout = $null
    $state.FailCreate = $false
    Git-Test init -q --bare --initial-branch=main $state.Remote
    Git-Test init -q --initial-branch=main $state.Seed
    Git-Test -C $state.Seed config user.name 'Release test'
    Git-Test -C $state.Seed config user.email 'release-test@example.invalid'
    New-Item -ItemType Directory -Path (Join-Path $state.Seed 'scripts') | Out-Null
    Copy-Item -LiteralPath (Join-Path $source 'scripts/packaging') -Destination (Join-Path $state.Seed 'scripts') -Recurse
    foreach ($path in @('Cargo.toml', 'README.md', 'README-zh.md', 'scripts/manifest-helpers.ps1', 'scripts/sync-manifest-hash.ps1', 'scripts/finalize-release.ps1')) {
        $file = Join-Path $source $path
        if (Test-Path -LiteralPath $file) { Copy-Item -LiteralPath $file -Destination (Join-Path $state.Seed $path) }
    }
    $version = [regex]::Match([IO.File]::ReadAllText((Join-Path $state.Seed 'Cargo.toml')), '(?m)^\[workspace\.metadata\.ruxcmd\]\r?\nversion = "([^"]+)"').Groups[1].Value
    if (-not $version) { throw 'Fixture source does not have the expected Cargo layout.' }
    foreach ($path in @('Cargo.toml', 'README.md', 'README-zh.md') + $paths + @(
        'scripts/packaging/winget/wangdxnum1.RuxCmd.yaml', 'scripts/packaging/winget/wangdxnum1.RuxCmd.locale.en-US.yaml'
    )) {
        $file = Join-Path $state.Seed $path
        $text = [IO.File]::ReadAllText($file).Replace($version, '0.6.0')
        if ($path -eq $paths[0]) { $text = $text -creplace '("hash":\s*")[0-9a-fA-F]{64}', ('${1}' + $hash) }
        if ($path -eq $paths[1]) { $text = $text -creplace '(InstallerSha256: )[0-9a-fA-F]{64}', ('${1}' + $hash.ToUpperInvariant()) }
        [IO.File]::WriteAllText($file, $text)
    }
    Git-Test -C $state.Seed remote add origin $state.Remote
    Git-Test -C $state.Seed add .
    Git-Test -C $state.Seed commit -qm 'Seed release manifest fixture'
    Git-Test -C $state.Seed push -q origin main
    $baseline = Get-RemoteRef main
    $first = Join-Path $caseRoot 'first checkout'
    $second = Join-Path $caseRoot 'second checkout'
    New-Checkout $first
    New-Checkout $second
    & $test
    Write-Host "PASS $name"
}

try {
    Invoke-Case 'verified twice without remote writes' {
        Assert-Equal (Invoke-Finalization $first) verified
        Assert-Equal (Invoke-Finalization $second -VerifyOnly) verified
        Assert-Equal (Get-RemoteBranches) main
        Assert-Equal (Get-RemoteRef main) $baseline
        Assert-Equal $state.Creates 0
    }
    Invoke-Case 'stale tag never creates a recovery branch' {
        Assert-Fails { Invoke-Finalization $first -ReleaseTag v0.5.25 } 'tag|workspace'
        Assert-Equal (Get-RemoteBranches) main
        Assert-Equal $state.Creates 0
    }
    Invoke-Case 'dry verification, create once, reuse, then verify after merge' {
        $state.Hash = 'b' * 64
        Assert-Equal (Invoke-Finalization $first -VerifyOnly) needs-sync
        Assert-Equal (Git-Test -C $first status --porcelain) ''
        Assert-Equal (Get-RemoteBranches) main
        Assert-Equal (Invoke-Finalization $first) @('pending-pr', $prUrl)
        $commit = Get-RemoteRef $recovery
        Assert-Equal (Get-RemoteBranches) @('main', $recovery)
        Assert-Equal (Get-RemoteRef main) $baseline
        Assert-Equal (Git-Test -C $state.Remote diff --name-only $baseline $commit) $paths
        Assert-Equal (Invoke-Finalization $second) @('pending-pr', $prUrl)
        Assert-Equal (Get-RemoteRef $recovery) $commit
        Assert-Equal $state.Creates 1
        # Act as the maintainer in this local fixture only.
        Git-Test -C $state.Remote update-ref refs/heads/main $commit
        $after = Join-Path (Split-Path $first) 'after merge'
        New-Checkout $after
        Assert-Equal (Invoke-Finalization $after) verified
        Assert-Equal $state.Creates 1
    }
    Invoke-Case 'recover after push succeeds but PR creation fails' {
        $state.Hash = 'b' * 64
        $state.FailCreate = $true
        Assert-Fails { Invoke-Finalization $first } 'create|POST'
        $commit = Get-RemoteRef $recovery
        if (-not $commit) { throw 'Expected recovery ref to survive failed PR creation.' }
        $state.FailCreate = $false
        Assert-Equal (Invoke-Finalization $second) @('pending-pr', $prUrl)
        Assert-Equal (Get-RemoteRef $recovery) $commit
        Assert-Equal $state.Creates 2
    }
    Invoke-Case 'reuse after unrelated same-version changes on main' {
        $state.Hash = 'b' * 64
        Assert-Equal (Invoke-Finalization $first) @('pending-pr', $prUrl)
        $commit = Get-RemoteRef $recovery
        Advance-UnrelatedMain
        $latest = Join-Path (Split-Path $first) 'latest checkout'
        New-Checkout $latest
        Assert-Equal (Invoke-Finalization $latest) @('pending-pr', $prUrl)
        Assert-Equal (Get-RemoteRef $recovery) $commit
        Assert-Equal $state.Creates 1
    }
    Invoke-Case 'main moves during POST and is not reported as pending' {
        $state.Hash = 'b' * 64
        $state.AdvanceMainOnCreate = $true
        Assert-Fails { Invoke-Finalization $first } 'main.*moved.*pull/123'
        Assert-Equal $state.Creates 1
        $latest = Join-Path (Split-Path $first) 'latest checkout'
        New-Checkout $latest
        Assert-Equal (Invoke-Finalization $latest) @('pending-pr', $prUrl)
        Assert-Equal $state.Creates 1
    }
    Invoke-Case 'commit ignores concurrent index and non-hash working tree changes' {
        $state.Hash = 'b' * 64
        $state.DirtyCheckout = $first
        Assert-Equal (Invoke-Finalization $first) @('pending-pr', $prUrl)
        $commit = Get-RemoteRef $recovery
        Assert-Equal (Git-Test -C $state.Remote diff --name-only $baseline $commit) $paths
        foreach ($path in $paths) {
            $before = Git-Test -C $state.Remote show "${baseline}:$path"
            $after = Git-Test -C $state.Remote show "${commit}:$path"
            $expected = if ($path -ceq $paths[0]) { $before -creplace $hash, $state.Hash }
                else { $before -creplace $hash.ToUpperInvariant(), $state.Hash.ToUpperInvariant() }
            Assert-Equal $after $expected
        }
        Assert-Equal (Git-Test -C $first diff --cached --name-only) 'README.md'
        Assert-Equal (Git-Test -C $first diff --name-only) $paths[0]
    }
    Invoke-Case 'conflicting branch cannot be overwritten' {
        $state.Hash = 'b' * 64
        Git-Test -C $state.Seed commit -qm 'Unrelated branch edit' --allow-empty
        Git-Test -C $state.Seed push -q origin "HEAD:refs/heads/$recovery"
        $conflict = Get-RemoteRef $recovery
        Assert-Fails { Invoke-Finalization $first } 'branch|diff|tree'
        Assert-Equal (Get-RemoteRef $recovery) $conflict
        Assert-Equal $state.Creates 0
    }
    Invoke-Case 'PR closed after the first listing is not reported as pending' {
        $state.Hash = 'b' * 64
        Assert-Equal (Invoke-Finalization $first) @('pending-pr', $prUrl)
        $state.CloseAfterList = $true
        Assert-Fails { Invoke-Finalization $second } 'still open.*pull/123'
        Assert-Equal $state.Creates 1
    }
    Invoke-Case 'matching branch does not reuse a PR for a different base' {
        $state.Hash = 'b' * 64
        Assert-Equal (Invoke-Finalization $first) @('pending-pr', $prUrl)
        $state.Prs[0].base.ref = 'other'
        $commit = Get-RemoteRef $recovery
        Assert-Fails { Invoke-Finalization $second } 'PR|pull request'
        Assert-Equal (Get-RemoteRef $recovery) $commit
        Assert-Equal $state.Creates 1
    }
    Invoke-Case 'main advances during verification, preventing any recovery write' {
        $state.Hash = 'b' * 64
        $state.AdvanceMain = $true
        Assert-Fails { Invoke-Finalization $first } 'main.*(?:moved|advanced|changed)'
        if ((Get-RemoteRef main) -eq $baseline) { throw 'Fixture failed to advance main.' }
        Assert-Equal (Get-RemoteBranches) main
        Assert-Equal $state.Creates 0
    }
} finally {
    if (Test-Path -LiteralPath $fixtureRoot) { Remove-Item -LiteralPath $fixtureRoot -Recurse -Force }
}
Write-Host 'Release finalization tests passed.'
