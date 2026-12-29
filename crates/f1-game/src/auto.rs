//! `--auto`: a run without a person, for tests and captures.

use f1_core::world::{Phase, World};

#[derive(Clone, Debug, Default)]
pub struct Auto {
    /// Stay on the main menu.
    pub menu: bool,
    pub windowed: bool,
    pub camera: u32,
    /// Write frame time percentiles here.
    pub stats: Option<String>,
    /// Play over the LAN.
    pub lan: Option<crate::app::lan::Script>,
    /// Timed input (`--script`); the autopilot then stays off.
    pub script: Vec<(u32, crate::script::Command)>,
    /// Autopilot level (`--pilot`); 0 is the default, 1.
    pub pilot: usize,
    /// Report only the last so many frames (`--stats-frames`); 0 reports all.
    pub last: usize,
    /// Ticks since loading, for the script.
    pub clock: u32,
    started: bool,
}

impl Auto {
    /// The game's own autopilot takes the wheel once the lights are out.
    pub fn drive(&mut self, world: &mut World) {
        if world.phase == Phase::Warmup {
            world.skip_warmup();
        }
        if self.script.is_empty() && !self.started && world.phase == Phase::Race {
            self.started = world.fsd_cmd(self.pilot.max(1));
        }
    }
}
