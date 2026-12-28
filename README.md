# JJAB F1

브라우저용 JavaScript(three.js) F1 레이싱 게임 "F1 서킷 레이서"를 Rust로 옮기는 저장소입니다. 렌더링, UI, 오디오, 네트워크는 [oeinoeingames/Engine](https://github.com/oeinoeingames/Engine)을 사용합니다.

## 현재 상태: 초기 뼈대

아직 게임이 아닙니다.

| 항목 | 상태 |
|---|---|
| 트랙 데이터(11개 서킷) 읽기와 차분 복원 | 구현 |
| 트랙 지오메트리, 물리, AI, 경기 규칙 | 미구현 |
| 차량·풍경 생성 | 미구현 (자리표시 크레이트) |
| LAN 멀티플레이 | 미구현 (자리표시 크레이트) |
| 게임 창 | 평지와 상자 차량, 한글 제목만 표시하는 최소 장면 |

## 필요한 환경

대상 플랫폼은 Windows x64와 macOS입니다. 아래는 Windows 10/11 x64 기준이며, macOS 빌드는 아직 확인하지 않았습니다. macOS에서는 Visual Studio 도구 대신 Xcode 명령줄 도구가 필요합니다.

- Rust (stable, MSVC 도구체인)
- Visual Studio C++ 빌드 도구와 Windows SDK
- Zig 0.17.x (`PATH`에 추가하거나 환경 변수 `ZIG`에 실행 파일 경로 지정)

Zig는 엔진을 빌드할 때 필요합니다. 빌드 전에 `scripts/setup-engine.ps1`(Windows) 또는 `sh scripts/setup-engine.sh`(macOS)를 한 번 실행해 고정 커밋의 엔진을 `vendor/engine`에 받고 패치를 적용합니다.

## 빌드와 실행

```powershell
cargo test -p f1-core          # 코어 테스트 (Zig 불필요)
cargo build -p f1-game
cargo run -p f1-game           # Esc로 종료
cargo run -p f1-game --release
```

## 크레이트 구성

| 경로 | 내용 |
|---|---|
| `crates/f1-core` | 창 없이 도는 순수 시뮬레이션. 엔진에 의존하지 않음 |
| `crates/f1-gen` | 절차적 메시·텍스처 생성 |
| `crates/f1-net` | 엔진 LAN 네트워킹(`engine::net`) 기반 멀티플레이 |
| `crates/f1-game` | 실행 파일. 화면, 입력, UI |
| `assets/tracks.json` | 서킷 데이터 |
| `docs/PORTING.md` | 이식 순서와 규칙 |

## 멀티플레이 방침

엔진에 내장된 LAN 네트워킹을 사용합니다. 같은 네트워크에서만 접속할 수 있으며, 이전 웹 버전과의 교차 접속과 인터넷 매치메이킹은 지원하지 않습니다. 온라인 리더보드는 옮기지 않고 최고 기록을 로컬에 저장합니다.

## 계획 (미구현)

- **렌더러**: 엔진의 고정 3D 파이프라인으로는 원본 화면을 재현할 수 없어 `crates/f1-render`(wgpu, DX12/Vulkan/Metal)를 만들고 작은 엔진 패치로 연결합니다. 엔진 소스는 커밋하지 않고, 설정 스크립트가 고정 리비전을 `vendor/engine`에 받아 패치를 적용합니다.
- **자동 업데이트**: 마지막 단계에서 GitHub Releases를 읽어 업데이트합니다(Windows, macOS). 설치 전에 묻고 서명을 검증합니다.

자세한 내용은 [docs/PORTING.md](docs/PORTING.md)를 참고하세요.

## 데이터 출처와 라이선스

- `assets/tracks.json`의 지오메트리: [TUMFTM racetrack-database](https://github.com/TUMFTM/racetrack-database) (LGPL-3.0)
- 고저차와 폴 기록: [TracingInsights](https://github.com/TracingInsights) (Apache-2.0)

이 저장소의 라이선스는 아직 정하지 않았습니다. 엔진 저장소에는 명시된 라이선스가 없으므로 엔진 소스를 이 저장소에 복사하지 않습니다.
