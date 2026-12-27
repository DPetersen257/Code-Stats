# Gathers the license files of every library the Windows app is built from.
param([Parameter(Mandatory)] [string] $Out)
$ErrorActionPreference = 'Stop'

$meta = cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
if ($LASTEXITCODE) { throw 'cargo metadata failed' }
$used = $meta.resolve.nodes.id

$text = foreach ($p in $meta.packages | Where-Object { $_.source -and $_.id -in $used } | Sort-Object name, version) {
    '=' * 80
    "$($p.name) $($p.version)"
    "License: $($p.license)"
    if ($p.repository) { $p.repository }
    $folder = Split-Path $p.manifest_path
    $files = Get-ChildItem $folder -File -Recurse -Depth 1 |
        Where-Object { $_.Name -match '^(licen[cs]e|copying|notice|copyright|ofl|ufl)' -or $_.Name -match 'license\.txt$' }
    foreach ($f in $files) { ''; "--- $($f.Name)"; ''; Get-Content $f.FullName -Raw }
    ''
}
Set-Content -Path $Out -Value $text
"Wrote the licenses of $(@($meta.packages | Where-Object { $_.source -and $_.id -in $used }).Count) libraries"
