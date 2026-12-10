# Verify packaging metadata offline, or compare it with a published checksum.
[CmdletBinding()]
param(
    [string]$ExpectedVersion,
    [string]$ReleaseTag,
    [string]$Repository,
    [switch]$AllowHashMismatch
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'manifest-helpers.ps1')
$root = Split-Path $PSScriptRoot -Parent
$version = Get-ManifestWorkspaceVersion (Join-Path $root 'Cargo.toml')
if ($ExpectedVersion -and $ExpectedVersion -cne $version) { throw "ExpectedVersion '$ExpectedVersion' != workspace '$version'." }
if ($AllowHashMismatch -and $ReleaseTag) { throw '-AllowHashMismatch cannot be combined with -ReleaseTag.' }
if ($ReleaseTag -and (Get-ReleaseTagVersion $ReleaseTag) -cne $version) {
    throw "Release tag '$ReleaseTag' does not match workspace '$version'."
}
if ($ReleaseTag) { $Repository = Resolve-PublishedReleaseRepository $Repository }
$manifests = @(Get-ValidatedPackagingManifests $root $version -AllowHashMismatch:$AllowHashMismatch -Repository $Repository)
if ($ReleaseTag) {
    $published = Get-PublishedZipSha256 $ReleaseTag $Repository
    if ($manifests[0].Hash.Value -ne $published) {
        throw "Manifest hash '$($manifests[0].Hash.Value)' != published $ReleaseTag ZIP checksum '$published'."
    }
    Write-Host "Published $ReleaseTag ZIP checksum matches both manifests ($published)."
} elseif ($AllowHashMismatch) {
    Write-Host 'Manifest metadata and hash formats match; hash equality was not checked.'
} else {
    Write-Host 'Manifests match the workspace version, URLs and hashes.'
}
