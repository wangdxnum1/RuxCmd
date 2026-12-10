# Sync only the packaging SHA256 fields, preserving existing bytes otherwise.
[CmdletBinding()]
param(
    [Parameter(Mandatory, ParameterSetName = 'Hash')]
    [string]$ZipSha256,
    [Parameter(Mandatory, ParameterSetName = 'Tag')]
    [string]$ReleaseTag,
    [string]$Repository
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'manifest-helpers.ps1')
$root = Split-Path $PSScriptRoot -Parent
$version = Get-ManifestWorkspaceVersion (Join-Path $root 'Cargo.toml')
if ($ReleaseTag -and (Get-ReleaseTagVersion $ReleaseTag) -cne $version) {
    throw "Release tag '$ReleaseTag' does not match workspace '$version'."
}
if ($ReleaseTag) { $Repository = Resolve-PublishedReleaseRepository $Repository }
$manifests = @(Get-ValidatedPackagingManifests $root $version -AllowHashMismatch -Repository $Repository)
if ($ReleaseTag) { $ZipSha256 = Get-PublishedZipSha256 $ReleaseTag $Repository }
$changed = Set-PackagingManifestHashes $manifests $ZipSha256
$verified = @(Get-ValidatedPackagingManifests $root $version -Repository $Repository)
if ($verified[0].Hash.Value -ne $ZipSha256) { throw 'Manifest hashes do not match the intended checksum.' }
Write-Host "Both $version manifests match ZIP checksum $ZipSha256."
if ($changed) { 'changed' } else { 'verified' }
