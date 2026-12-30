//! Entry points: the window, `--auto` runs and the engine's headless test.

use crate::app::{create, App};
use crate::auto::Auto;
use crate::setup::default_settings;
use crate::store::Store;

fn host_error(e: i32) -> String {
    format!("host error {e}")
}

/// Play in a browser page.
#[cfg(target_family = "wasm")]
pub fn web() -> Result<(), String> {
    let mut store = Store::open().ok();
    let settings = store
        .as_mut()
        .map_or_else(default_settings, Store::settings);
    let mut game = App::new(settings, None)?;
    game.store = store;
    let (mut app, mut audio) = create(game);
    crate::web::install(app.game.hook());
    engine::host::run(
        &mut app,
        &mut audio,
        engine::host::Options {
            title: c"JJAB F1",
            ui: true,
            mouse_look: true,
            ..Default::default()
        },
    )
    .map_err(host_error)?;
    Ok(())
}

/// Play in a window.
#[cfg(not(target_family = "wasm"))]
pub fn play(quality: Option<String>) -> Result<(), String> {
    // A store that cannot be opened only costs the saved settings.
    let mut store = Store::open().map_err(|e| eprintln!("{e}")).ok();
    let mut settings = store
        .as_mut()
        .map_or_else(default_settings, Store::settings);
    if quality.is_some() {
        settings.preset = quality;
    }
    let mut game = App::new(settings, None)?;
    game.store = store;
    game.updater.enable(game.store.as_ref());
    let (mut app, mut audio) = create(game);
    engine::host::run(
        &mut app,
        &mut audio,
        engine::host::Options {
            title: c"JJAB F1",
            ui: true,
            mouse_look: true,
            ..Default::default()
        },
    )
    .map_err(host_error)?;
    app.game.save();
    let updater = std::mem::take(&mut app.game.updater);
    let error = app.game.error.take();
    // The new version opens the saved files, so let go of them first.
    drop((app, audio));
    updater.install()?;
    error.map_or(Ok(()), Err)
}

/// The engine's `--engine-test` requests, without a window.
#[cfg(not(target_family = "wasm"))]
pub fn engine_test() -> std::process::ExitCode {
    engine::testing::command(
        |_, _| create(App::new(default_settings(), None).expect("game setup")),
        |app| engine::testing::json!({ "ticks": app.game.ticks }),
    )
}

/// `--auto <track> <vehicle> <mode> [--seconds N] [--capture-at T png]
/// [--stats json] [--window] [--camera 0-5] [--size W H] [--quality key]
/// [--res lines]
/// [--ai N] [--split lr|tb] [--pilot 1-5] [--stats-frames N]
/// [--laps N] [--script file]` (see `script.rs`). A track of `menu` stays on the main menu of the default track.
pub fn auto(args: &[String]) -> Result<(), String> {
    let (args, lan) = crate::app::lan::Script::parse(args)?;
    let mut it = args.iter();
    let mut word = |what: &str| it.next().cloned().ok_or(format!("missing {what}"));
    let (track, vehicle, mode) = (word("track")?, word("vehicle")?, word("mode")?);
    let mut settings = default_settings();
    let mut auto = Auto::default();
    let mut seconds = 15.0f64;
    let mut capture = None;
    let (mut width, mut height) = (1920u32, 1080u32);
    if track == "menu" {
        auto.menu = true;
    } else {
        settings.track = track;
    }
    settings.car = vehicle;
    settings.mode = mode;
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or(format!("{arg} needs a value"));
        let number = |v: &String| v.parse::<u32>().map_err(|_| format!("bad number {v}"));
        match arg.as_str() {
            "--seconds" => seconds = value()?.parse().map_err(|_| "bad --seconds")?,
            "--capture-at" => {
                let at: f64 = value()?.parse().map_err(|_| "bad capture time")?;
                let path = std::ffi::CString::new(value()?.as_str()).map_err(|_| "bad path")?;
                capture = Some((at, path));
            }
            "--stats" => auto.stats = Some(value()?.clone()),
            "--script" => {
                let path = value()?;
                let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
                auto.script = crate::script::parse(&text)?;
                // compared with the original, which has neither
                settings.tyre_sim = false;
                settings.weather = "clear".into();
            }
            "--laps" => settings.laps = number(value()?)?,
            "--window" => auto.windowed = true,
            "--pilot" => auto.pilot = number(value()?)? as usize,
            "--stats-frames" => auto.last = number(value()?)? as usize,
            "--camera" => auto.camera = number(value()?)? % crate::camera::MODES,
            "--size" => {
                width = number(value()?)?;
                height = number(value()?)?;
            }
            "--weather" => settings.weather = value()?.clone(),
            "--hour" => settings.hour = value()?.clone(),
            "--res" => settings.resolution = number(value()?)?,
            "--quality" => settings.preset = Some(value()?.clone()),
            "--ai" => settings.n_ai = number(value()?)?,
            "--split" => {
                settings.two.on = true;
                settings.two.split = value()?.clone();
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    auto.menu |= lan.is_some();
    auto.lan = lan;
    let windowed = auto.windowed;
    let stats = auto.stats.clone();
    let frames = (seconds * 60.).round().max(1.) as u32;
    let capture_frame = capture
        .as_ref()
        .map(|c| ((c.0 * 60.).round() as u32).min(frames - 1));
    let (mut app, mut audio) = create(App::new(settings, Some(auto))?);
    app.game.info.borrow_mut().size = [width, height];
    engine::host::run(
        &mut app,
        &mut audio,
        engine::host::Options {
            title: c"JJAB F1",
            ui: true,
            width,
            height,
            offscreen: !windowed,
            max_frames: frames,
            capture_frame,
            capture_path: capture.as_ref().map(|c| c.1.as_c_str()),
            ..Default::default()
        },
    )
    .map_err(host_error)?;
    let report = report(&app.game);
    println!("{report}");
    if let Some(path) = stats {
        std::fs::write(&path, report).map_err(|e| format!("{path}: {e}"))?;
    }
    app.game.error.take().map_or(Ok(()), Err)
}

/// Percentiles of the race frames, as JSON.
fn report(app: &App) -> String {
    let last = app.auto.as_ref().map_or(0, |a| a.last);
    let row = |values: &[f32]| -> String {
        // The first frames build pipelines and bake the sky.
        let skip = match last {
            0 => 30,
            n => values.len().saturating_sub(n),
        };
        let mut v = values[values.len().min(skip)..].to_vec();
        if v.is_empty() {
            return "null".into();
        }
        v.sort_by(f32::total_cmp);
        let at = |q: f32| v[((v.len() - 1) as f32 * q) as usize];
        format!(
            "{{\"n\":{},\"mean\":{:.2},\"p50\":{:.2},\"p95\":{:.2},\"p99\":{:.2}}}",
            v.len(),
            v.iter().sum::<f32>() / v.len() as f32,
            at(0.5),
            at(0.95),
            at(0.99)
        )
    };
    let info = app.info.borrow();
    let intervals: Vec<f32> = info.intervals.iter().map(|t| t * 1000.).collect();
    let renderer = app.renderer.borrow();
    let s = renderer.stats();
    format!(
        "{{\"adapter\":{:?},\"quality\":\"{}\",\"size\":{:?},\"internal\":{:?},\"msaa\":{},\
         \"draws\":{},\"triangles\":{},\"ms\":{{\"interval\":{},\"sim\":{},\"build\":{},\
         \"encode\":{},\"gpu\":{}}},\"passes\":{{{}}}}}",
        info.adapter,
        renderer.quality().name,
        info.size,
        s.internal_size,
        s.msaa,
        s.draw_calls,
        s.triangles,
        row(&intervals),
        row(&app.timings.sim),
        row(&app.timings.build),
        row(&info.encode),
        row(&info.gpu),
        info.passes
            .iter()
            .map(|(name, t)| format!("\"{name}\":{}", row(t)))
            .collect::<Vec<_>>()
            .join(","),
    )
}
