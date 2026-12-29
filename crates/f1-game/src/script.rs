//! `--script`: timed input for an `--auto` run, so a check or a capture can
//! be repeated. The original is driven by the same file in the browser.
//!
//! One command per line, `<seconds> <command> [arguments]`, counted from the
//! first tick after loading: `down CODE`, `up CODE`, `tap CODE` (keyboard
//! codes as in the key dialog), `click X Y` (logical pixels), `blur`,
//! `fsd LEVEL`, `record CAR SECONDS`, `damage AMOUNT`,
//! `at U V DEGREES` (move the car in the free-roam city), `pad BUTTON 1|0` (a
//! button of the first pad, numbered as the engine does) and `log`.

use f1_ui::input::hid;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Key(u16, bool),
    Pad(u8, bool),
    /// The pointer goes down (and comes up on the next tick).
    Click(f32, f32),
    Release,
    Blur,
    Fsd(usize),
    Record(String, f64),
    Damage(f64),
    At([f64; 3]),
    Log,
}

/// The commands by the tick they are due at, in order.
pub fn parse(text: &str) -> Result<Vec<(u32, Command)>, String> {
    let mut steps = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let bad = || format!("bad script line: {line}");
        let words: Vec<&str> = line.split_whitespace().collect();
        let number = |i: usize| {
            words
                .get(i)
                .and_then(|w| w.parse::<f64>().ok())
                .filter(|n| n.is_finite())
                .ok_or_else(bad)
        };
        let key = || words.get(2).and_then(|c| hid(c)).ok_or_else(bad);
        let tick = (number(0)? * 60.).round().max(0.) as u32;
        match *words.get(1).ok_or_else(bad)? {
            "down" => steps.push((tick, Command::Key(key()?, true))),
            "up" => steps.push((tick, Command::Key(key()?, false))),
            "tap" => {
                steps.push((tick, Command::Key(key()?, true)));
                steps.push((tick + 1, Command::Key(key()?, false)));
            }
            "click" => {
                let at = (number(2)? as f32, number(3)? as f32);
                steps.push((tick, Command::Click(at.0, at.1)));
                steps.push((tick + 1, Command::Release));
            }
            "pad" => steps.push((tick, Command::Pad(number(2)? as u8, number(3)? != 0.))),
            "blur" => steps.push((tick, Command::Blur)),
            "fsd" => steps.push((tick, Command::Fsd(number(2)? as usize))),
            "record" => {
                let car = words.get(2).ok_or_else(bad)?.to_string();
                steps.push((tick, Command::Record(car, number(3)?)));
            }
            "damage" => steps.push((tick, Command::Damage(number(2)?))),
            "at" => steps.push((tick, Command::At([number(2)?, number(3)?, number(4)?]))),
            "log" => steps.push((tick, Command::Log)),
            _ => return Err(bad()),
        }
    }
    steps.sort_by_key(|s| s.0);
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_become_ticks_in_order() {
        let steps = parse("1 tap Escape # pause\n\n0.5 down KeyW").expect("script");
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].0, 30);
        assert_eq!(steps[2].0, 61);
        assert!(parse("1 down Nothing").is_err());
        assert!(parse("x log").is_err());
    }
}
