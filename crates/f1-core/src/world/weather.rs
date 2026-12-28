//! 날씨를 월드에 적용한다: 바퀴 밑의 미끄러움, 바퀴 자국, 바람, AI가 볼 접지력.

use super::*;
use crate::weather::{WeatherState, BIN};

impl World {
    /// 날씨를 만든다. 흙길 트랙이 아니거나 맑음이면 아무것도 없다.
    pub(crate) fn set_weather(&mut self, seed: u32) {
        let kind = self.options.weather.resolve(seed);
        let dirt = self.track.dirt;
        self.weather = (crate::physics::m::truthy(dirt) && kind != WeatherKind::Clear).then(|| {
            Box::new(WeatherState::new(
                kind,
                seed,
                self.track.len,
                self.track.ds,
                dirt > 1.0,
            ))
        });
    }

    /// 화면, 소리, UI가 읽는 날씨. 맑음이면 없다.
    pub fn weather(&self) -> Option<&WeatherState> {
        self.weather.as_deref()
    }

    /// 물리 스텝 전에 한 틱.
    pub(crate) fn weather_tick(&mut self, h: f64) {
        let Some(mut w) = self.weather.take() else {
            return;
        };
        let t = self.track.clone();
        if self.tk % 12 == 1 {
            w.advance(self.race_t);
        }
        let chill = 8.0 * w.sky.rain + 22.0 * w.sky.snow + 5.0 * w.sky.fog;
        let wind = w.sky.wind;
        for (k, c) in self.cars.iter_mut().enumerate() {
            // 견인차는 일을 해야 하므로 영향을 받지 않는다
            if c.kind == VehicleId::Tow || c.towed || c.kin {
                continue;
            }
            if let Some(s) = c.tyre_model.sim.as_mut() {
                s.chill = chill;
            }
            c.wind = wind;
            if c.air != 0 {
                if !c.far {
                    c.p[0] += wind[0] * 0.25 * h;
                    c.p[2] += wind[1] * 0.25 * h;
                }
                continue;
            }
            let off = c.spec.off.unwrap_or(0.0);
            if !c.far && !c.asleep {
                for wh in &mut c.wh {
                    wh.slick = w.slick(wh.o.i, wh.o.d, off);
                }
            }
            if c.speed > 3.0 {
                let half = (c.d.tf / 2.0).min(BIN);
                // 좌우 바퀴 (앞뒤는 같은 자국)
                for side in [-half, half] {
                    w.mark(c.loc.i, c.loc.d + side, 2.0 * c.speed * h);
                }
            }
            // AI와 제동 보조: 지금과 앞길의 접지력
            if (self.tk as usize + k) % 10 == 0 {
                let ahead = (c.speed * 1.2).max(20.0);
                let loss = |d: f64, at: f64| {
                    let j = t.idx(c.loc.i as i64 + (at / t.ds) as i64);
                    let d = if at == 0.0 { d } else { f64::from(t.line[j]) };
                    w.slick(j, d, off).loss
                };
                let here = loss(c.loc.d, 0.0);
                let mut mean = here;
                let mut worst = here;
                for q in [0.3, 0.6, 1.0] {
                    let l = loss(c.loc.d, ahead * q);
                    mean += l;
                    worst = worst.max(l);
                }
                let mut grip = 1.0 - (mean / 4.0 + worst) / 2.0;
                // 안 보이면 더 조심한다
                if w.sky.visibility < 200.0 {
                    grip *= 0.9;
                }
                c.road_grip = grip.clamp(0.2, 1.0);
            }
        }
        self.weather = Some(w);
    }
}
