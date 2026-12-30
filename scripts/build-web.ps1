# 브라우저에서 더블클릭으로 여는 HTML 파일 하나를 만든다. docs/WEB.md 참고.
#   -Out <path>  만든 파일을 이 곳에도 복사한다
param([string]$Out)
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root 'dist/web'
$tools = Join-Path $root 'target/web-tools'
$utf8 = New-Object System.Text.UTF8Encoding $false

# 매개변수를 선언하면 -p 같은 cargo 옵션을 PowerShell이 가로챈다.
function Invoke-Checked {
    $program, $rest = $args
    & $program @rest
    if ($LASTEXITCODE -ne 0) { throw "$args failed" }
}

# wasm-bindgen 명령은 Cargo.toml 에 고정한 버전과 같아야 한다.
$bindgen = Join-Path $tools 'bin/wasm-bindgen.exe'
if (-not (Test-Path $bindgen)) {
    Invoke-Checked rustup target add wasm32-unknown-unknown
    Invoke-Checked cargo install wasm-bindgen-cli --version 0.2.131 --locked --root $tools
}

Push-Location $root
$flags = $env:RUSTFLAGS
try {
    # 엔진의 페이지 스크립트가 함수 표를 써야 하고, 서킷을 짓는 데 스택이 더 든다.
    $env:RUSTFLAGS = '-C link-arg=--export-table -C link-arg=-zstack-size=8388608'
    Invoke-Checked cargo rustc --release -p f1-game --lib --target wasm32-unknown-unknown --crate-type cdylib
    Invoke-Checked $bindgen --target web --no-typescript --keep-lld-exports --out-dir $dist --out-name f1 target/wasm32-unknown-unknown/release/f1_game.wasm
} finally {
    $env:RUSTFLAGS = $flags
    Pop-Location
}

# ES 모듈은 file:// 에서 못 읽으므로 보통 스크립트 하나로 합친다.
$glue = [IO.File]::ReadAllText((Join-Path $dist 'f1.js'), $utf8)
$glue = $glue -replace '(?m)^import \* as (\w+) from [''"]env[''"];?', 'const $1 = new Proxy({}, {get: (_, name) => (...a) => ENV[name](...a)});'
$glue = $glue -replace '(?m)^export \{[^}]*\};?', ''
$glue = $glue -replace '(?m)^export default \w+;?', ''
$glue = $glue -replace '(?m)^export ', ''
$glue = $glue -replace 'new URL\([^)]*import\.meta\.url\)', 'undefined'
if ($glue -match '(?m)^\s*import |import\.meta') { throw 'the wasm-bindgen output changed: it still needs a module' }

$engine = [IO.File]::ReadAllText((Join-Path $root 'vendor/engine/platform/web/host.js'), $utf8)
$engine = $engine -replace '(?m)^export ', ''

$packed = New-Object IO.MemoryStream
$gzip = New-Object IO.Compression.GZipStream($packed, [IO.Compression.CompressionLevel]::Optimal)
$wasm = [IO.File]::ReadAllBytes((Join-Path $dist 'f1_bg.wasm'))
$gzip.Write($wasm, 0, $wasm.Length)
$gzip.Close()
$base64 = [Convert]::ToBase64String($packed.ToArray())

$boot = [IO.File]::ReadAllText((Join-Path $root 'web/boot.js'), $utf8)
# 각자 이름이 겹치지 않게 wasm-bindgen 글루와 호스트를 따로 감싼다.
$script = @"
let ENV;
const glue = (() => {
$glue
return { init: __wbg_init, f1_prepare, f1_start, f1_draw };
})();
$engine
const WASM_GZIP_BASE64 = "$base64";
const wasmInit = glue.init, f1_prepare = glue.f1_prepare, f1_start = glue.f1_start, f1_draw = glue.f1_draw;
$boot
"@
$page = [IO.File]::ReadAllText((Join-Path $root 'web/index.html'), $utf8).Replace('/*SCRIPT*/', $script)
$file = Join-Path $dist 'f1.html'
[IO.File]::WriteAllText($file, $page, $utf8)
Write-Host ("{0} ({1:N1} MB)" -f $file, ((Get-Item $file).Length / 1MB))
if ($Out) {
    Copy-Item -LiteralPath $file -Destination $Out -Force
    Write-Host "copied to $Out"
}
