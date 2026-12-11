#Requires -Version 7.0
param([Parameter(Mandatory)][string]$BinDir)
. (Join-Path $PSScriptRoot '../common.ps1')

$directory = Get-FileSystemPath $BinDir
$sortExe = Join-Path $directory 'sort.exe'
$uniqExe = Join-Path $directory 'uniq.exe'
$headExe = Join-Path $directory 'head.exe'
$numfmtExe = Join-Path $directory 'numfmt.exe'
foreach ($path in @($sortExe, $uniqExe, $headExe, $numfmtExe)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing PowerShell pipeline executable: $path" }
}

$parent = [IO.Path]::GetTempPath()
$root = Join-Path $parent "rux-pwsh-pipe-$([guid]::NewGuid().ToString('N'))"
# Native commands update caller-visible state, even inside a child script block.
$exitCodeVariable = Get-Variable -Name LASTEXITCODE -Scope Global -ErrorAction Ignore
$hadExitCode = $null -ne $exitCodeVariable
$previousExitCode = if ($hadExitCode) { $exitCodeVariable.Value }
try {
    [IO.Directory]::CreateDirectory($root) | Out-Null
    $inputFile = Join-Path $root '数据 输入.txt'
    [IO.File]::WriteAllText($inputFile, "b`nc`nb`na`na`nb`n")
    $sortError = Join-Path $root 'sort.err'
    $uniqError = Join-Path $root 'uniq.err'
    $headError = Join-Path $root 'head.err'
    $PSNativeCommandUseErrorActionPreference = $true
    $rows = @(
        & $sortExe -- $inputFile 2> $sortError |
            & $uniqExe -c 2> $uniqError |
            & $headExe -n 2 2> $headError
    )
    # Unlike $LASTEXITCODE, $? detects failure of any pipeline stage on PowerShell 7.0 too.
    $pipelineSucceeded = $?
    if (-not $pipelineSucceeded -or $rows.Count -ne 2 -or $rows[0] -cne '      2 a' -or $rows[1] -cne '      3 b') {
        throw "PowerShell sort | uniq -c | head: unexpected result (success=$pipelineSucceeded): [$($rows -join '], [')]."
    }
    foreach ($path in @($sortError, $uniqError, $headError)) {
        if ((Get-Item -LiteralPath $path).Length -ne 0) { throw "PowerShell pipeline: $([IO.Path]::GetFileName($path)) was not empty." }
    }
    Write-Host 'PowerShell pipeline passed: sort | uniq -c | head (Chinese and space in input path).'

    $stdout = Join-Path $root 'numfmt.out'
    $stderr = Join-Path $root 'numfmt.err'
    $csv = 'h1,h2,h3', '1,,1024', '2,,2048'
    $numfmtArgs = '-d,', '--field=2', '--header=1', '--from=auto', '--to=si'
    if ($PSVersionTable.PSVersion -lt [version]'7.2') {
        # Older PowerShell treats redirected native stderr as ErrorRecords subject to Stop.
        # Capture the raw records here rather than checking formatted error text in a file.
        $capture = & {
            $ErrorActionPreference = 'Continue'
            $records = @($csv | & $numfmtExe @numfmtArgs 2>&1)
            [pscustomobject]@{ Code = $LASTEXITCODE; Records = $records }
        }
        $code = $capture.Code
        $lines = @($capture.Records | Where-Object { $_ -is [string] })
        $errors = @($capture.Records | Where-Object { $_ -is [System.Management.Automation.ErrorRecord] } | ForEach-Object { $_.Exception.Message })
    } else {
        $code = & {
            # This failure is part of the contract; don't turn exit 2 into a terminating error.
            $PSNativeCommandUseErrorActionPreference = $false
            $csv | & $numfmtExe @numfmtArgs > $stdout 2> $stderr
            $LASTEXITCODE
        }
        $lines = [IO.File]::ReadAllLines($stdout)
        $errors = [IO.File]::ReadAllLines($stderr)
    }
    if ($code -ne 2) { throw "PowerShell numfmt invalid CSV: expected exit 2, got $code." }
    if ($lines.Count -ne 2 -or $lines[0] -cne 'h1,h2,h3' -or $lines[1] -cne '1,') {
        throw 'PowerShell numfmt invalid CSV: expected only the header and 1, prefix.'
    }
    if ($PSVersionTable.PSVersion -ge [version]'7.4') {
        $prefix = [Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes($stdout))
        if ($prefix -cne "h1,h2,h3`n1,") { throw 'PowerShell numfmt invalid CSV: expected no newline after the 1, prefix.' }
    }
    if ($errors.Count -ne 1 -or $errors[0] -cne "numfmt: invalid number: ''") {
        throw "PowerShell numfmt invalid CSV: unexpected stderr: [$($errors -join '], [')]."
    }
    Write-Host 'PowerShell redirection passed: numfmt invalid CSV (partial stdout, stderr, exit 2).'
} finally {
    # Don't make the parent runner exit with numfmt's intentionally nonzero status.
    if ($hadExitCode) {
        $global:LASTEXITCODE = $previousExitCode
    } else {
        Remove-Variable -Name LASTEXITCODE -Scope Global -ErrorAction Ignore
    }
    Remove-OwnedDirectory $root $parent
}
