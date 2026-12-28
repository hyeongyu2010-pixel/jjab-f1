#[global_allocator]
static ALLOCATOR: engine::diagnostics::TrackedAllocator<std::alloc::System> =
    engine::diagnostics::TrackedAllocator(std::alloc::System);

#[cfg(any(windows, target_os = "macos"))]
fn main() -> std::process::ExitCode {
    // The DirectX shader compiler (FXC) fails on a renderer shader in optimized
    // builds, so Windows uses Vulkan unless the player asks otherwise.
    if cfg!(all(windows, not(debug_assertions)))
        && std::env::var_os("RELAY_GRAPHICS_BACKEND").is_none()
    {
        std::env::set_var("RELAY_GRAPHICS_BACKEND", "vulkan");
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let result = match args.first().map(String::as_str) {
        // 엔진의 헤드리스 시험 진입점. 표준 입력으로 JSON 요청을 받는다.
        Some("--engine-test") => return f1_game::run::engine_test(),
        Some("--auto") => f1_game::run::auto(&args[1..]),
        _ if has("--render-demo") || has("--capture") => {
            demo_options(&args).and_then(f1_game::demo::run)
        }
        None => f1_game::run::play(None),
        Some("--quality") if args.len() == 2 => f1_game::run::play(Some(args[1].clone())),
        Some(a) => Err(format!("unknown argument {a}")),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn main() -> std::process::ExitCode {
    eprintln!("JJAB F1 runs on Windows and macOS.");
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
