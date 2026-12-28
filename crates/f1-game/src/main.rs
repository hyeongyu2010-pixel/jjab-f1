#[global_allocator]
static ALLOCATOR: engine::diagnostics::TrackedAllocator<std::alloc::System> =
    engine::diagnostics::TrackedAllocator(std::alloc::System);

fn main() -> std::process::ExitCode {
    // 엔진의 헤드리스 시험 진입점. 표준 입력으로 JSON 요청을 받는다.
    if std::env::args().nth(1).as_deref() == Some("--engine-test") {
        return engine::testing::command(
            |_, headless| f1_game::create(headless),
            |app| engine::testing::json!({ "ticks": app.game.ticks }),
        );
    }
    #[cfg(any(target_os = "macos", windows, target_family = "wasm"))]
    if f1_game::run().is_ok() {
        return std::process::ExitCode::SUCCESS;
    }
    std::process::ExitCode::FAILURE
}
