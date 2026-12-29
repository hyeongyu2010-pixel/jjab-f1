#!/bin/sh
# 업데이트 서명 키를 만든다. 한 번만, 게임을 배포하는 사람이 직접 실행한다.
# 비밀 키는 저장소 밖에 두고, 공개 키만 crates/f1-update/release-key.pub 에 적는다.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
dir="$HOME/.jjab-f1"
private="$dir/release-signing-key"
public="$root/crates/f1-update/release-key.pub"

[ ! -e "$private" ] || { echo "이미 키가 있습니다: $private"; exit 1; }
if grep -Eq '^[0-9a-fA-F]{64}' "$public"; then
    echo "저장소에 이미 공개 키가 있습니다. (docs/RELEASE.md)"
    exit 1
fi
umask 077
mkdir -p "$dir"
cd "$root"
cargo run -q -p f1-update --bin f1-release -- keygen "$private" "$public"
echo
echo "키를 만들었습니다. 비밀 키: $private (저장소에 넣지 마세요)"
echo "GitHub의 Actions secret F1_SIGNING_KEY 에 그 내용을 넣고,"
echo "crates/f1-update/release-key.pub 를 커밋해서 올리세요."
