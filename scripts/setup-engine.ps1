# Fetches the pinned engine revision into vendor/engine and applies our patch.
# The engine has no license, so its sources are never committed here.
#   -Source <path or url>  clone from somewhere else (or set ENGINE_SOURCE)
#   -Force                 discard local edits in vendor/engine and re-apply
param([string]$Source = $env:ENGINE_SOURCE, [switch]$Force)
$ErrorActionPreference = 'Stop'

$rev = '8f37858e966d8d64818e8bed6ce0f2e5a2f2b967'
if (-not $Source) { $Source = 'https://github.com/oeinoeingames/Engine.git' }
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'vendor/engine'
$patch = Join-Path $root 'patches/engine-gpu-hook.patch'

function Invoke-Git {
    & git @args
    if ($LASTEXITCODE -ne 0) { throw "git $($args -join ' ') failed" }
}

if (-not (Test-Path (Join-Path $dir '.git'))) {
    Invoke-Git -c core.autocrlf=false clone --quiet --no-checkout $Source $dir
    Invoke-Git -C $dir config core.autocrlf false
    Invoke-Git -C $dir -c advice.detachedHead=false checkout --quiet $rev
}
$head = (& git -C $dir rev-parse HEAD)
if ($head -ne $rev) { throw "vendor/engine is at $head, expected $rev. Delete vendor/engine and run again." }

if ($Force) {
    Invoke-Git -C $dir reset --quiet --hard $rev
    Invoke-Git -C $dir clean --quiet -fd
}
$changes = & git -C $dir status --porcelain
if (-not $changes) {
    Invoke-Git -C $dir apply --whitespace=nowarn $patch
    Write-Host "engine $rev ready (patch applied)"
    return
}
& git -C $dir apply --reverse --check $patch
if ($LASTEXITCODE -ne 0) {
    throw 'vendor/engine has local edits that differ from the patch. Re-run with -Force to discard them.'
}
Write-Host "engine $rev ready (patch already applied)"
