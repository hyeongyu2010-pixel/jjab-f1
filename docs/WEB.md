# 브라우저 버전

설치 없이 더블클릭으로 여는 HTML 파일 하나입니다. 최신 Chrome이나 Edge(WebGPU)가 필요합니다.

## 만들기

```
.\scripts\build-web.ps1 -Out ..\play\"F1 서킷 레이서 최신.html"
```

처음에는 wasm 대상과 `wasm-bindgen` 도구를 받습니다. 결과는 `dist/web/f1.html`(git에 올리지 않음)
이고 `-Out`을 주면 그곳에도 복사합니다. 먼저 `scripts/setup-engine.ps1`이 되어 있어야 합니다.

## exe와 다른 점

- LAN 멀티플레이와 자동 업데이트가 없습니다. LAN은 exe에서만 됩니다.
- 스레드가 없어 서킷을 불러오는 동안 화면이 잠시 멈춥니다.
- 설정, 돈, 차는 브라우저의 저장 공간(localStorage)에 남습니다. exe의 저장과는 따로입니다.
- 소리는 첫 클릭이나 키 입력 뒤에 납니다. 패드 진동은 없습니다.
- Esc는 먼저 마우스 고정을 풉니다. F1~F12와 Ctrl+W는 브라우저가 가져갑니다.

## 배포 전에

이 파일에는 라이선스 표시가 없는 엔진(oeinoeingames/Engine)의 코드가 들어갑니다. 남에게 주거나
웹에 올리기 전에 `docs/RELEASE.md`의 주의를 읽으세요.
