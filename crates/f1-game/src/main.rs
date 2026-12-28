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
    #[cfg(any(windows, target_os = "macos"))]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args
            .iter()
            .any(|a| a == "--render-demo" || a == "--capture")
        {
            return match demo_options(&args).and_then(f1_game::demo::run) {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::ExitCode::FAILURE
                }
            };
        }
    }
    #[cfg(any(target_os = "macos", windows, target_family = "wasm"))]
    if f1_game::run().is_ok() {
        return std::process::ExitCode::SUCCESS;
    }
    std::process::ExitCode::FAILURE
}

/// `--render-demo [--quality low|mid|high|ultra|extreme] [--split lr|tb]
/// [--capture <w> <h> <png>] [--frames <n>] [--no-ui] [--plain] [--auto-res]
/// [--effects]`
#[cfg(any(windows, target_os = "macos"))]
fn demo_options(args: &[String]) -> Result<f1_game::demo::DemoOptions, String> {
    use f1_render::{Quality, Split};
    let mut options = f1_game::demo::DemoOptions::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--render-demo" => {}
            "--no-ui" => options.ui = false,
            "--plain" => options.plain = true,
            "--auto-res" => options.auto_resolution = true,
            "--effects" => options.effects = true,
            "--quality" => {
                options.quality = Quality::by_key(value()?).ok_or("unknown quality")?;
            }
            "--split" => {
                options.split = match value()?.as_str() {
                    "lr" => Split::LeftRight,
                    "tb" => Split::TopBottom,
                    _ => return Err("--split is lr or tb".into()),
                };
            }
            "--frames" => options.frames = value()?.parse().map_err(|_| "bad --frames")?,
            "--capture" => {
                let width = value()?.parse().map_err(|_| "bad width")?;
                let height = value()?.parse().map_err(|_| "bad height")?;
                let path = std::ffi::CString::new(value()?.as_str()).map_err(|_| "bad path")?;
                options.capture = Some((width, height, path));
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    Ok(options)
}
