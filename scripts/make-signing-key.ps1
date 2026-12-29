# 업데이트 서명 키를 만든다. 한 번만, 게임을 배포하는 사람이 직접 실행한다.
# 비밀 키는 저장소 밖에 두고, 공개 키만 crates/f1-update/release-key.pub 에 적는다.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $env:USERPROFILE '.jjab-f1'
$private = Join-Path $dir 'release-signing-key'
$public = Join-Path $root 'crates/f1-update/release-key.pub'

if (Test-Path $private) {
    throw "이미 키가 있습니다: $private  (새로 만들면 이미 배포한 게임이 업데이트를 받지 못합니다)"
}
if (Select-String -Path $public -Pattern '^[0-9a-fA-F]{64}' -Quiet) {
    throw '저장소에 이미 공개 키가 있습니다. 비밀 키를 잃어버린 것이 아니라면 그 키를 쓰세요. (docs/RELEASE.md)'
}
New-Item -ItemType Directory -Force $dir | Out-Null
Push-Location $root
try {
    cargo run -q -p f1-update --bin f1-release -- keygen $private $public
    if ($LASTEXITCODE -ne 0) { throw '키를 만들지 못했습니다' }
} finally {
    Pop-Location
}
Write-Host ''
Write-Host '키를 만들었습니다. 이제 할 일:'
Write-Host "1. 비밀 키 파일: $private"
Write-Host '   - 남에게 보여주거나 저장소에 넣지 마세요. USB 등에 한 부 더 보관하세요.'
Write-Host '2. GitHub 저장소 > Settings > Secrets and variables > Actions > New repository secret'
Write-Host '   - Name: F1_SIGNING_KEY'
Write-Host '   - Secret: 위 파일의 내용 한 줄 (메모장으로 열어 복사)'
Write-Host '3. 공개 키를 저장소에 올리세요:'
Write-Host '   git commit -m "Add the release public key" -- crates/f1-update/release-key.pub'
Write-Host '   git push'
