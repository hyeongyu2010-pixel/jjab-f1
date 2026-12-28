//! The local leaderboard: its saved file and the trackside screen.

use super::App;
use crate::store::Store;
use f1_core::vehicles::VehicleId;
use f1_scenery::canvas::{leaderboard, BoardRow};
use f1_ui::records::Records;

impl App {
    /// Read the saved board, once, when there is a store.
    pub(super) fn load_records(&mut self) {
        if let Some(saved) = self.store.as_mut().and_then(Store::take_records) {
            self.ui.records = Records::new(&self.raw, Some(&saved));
            self.update_board();
        }
    }

    /// Write the board if it changed.
    pub(super) fn save_records(&mut self) {
        let Some(store) = &mut self.store else {
            return;
        };
        if let Some(data) = self.ui.records.take_save() {
            if let Err(e) = store.save_records(&data) {
                eprintln!("leaderboard not saved: {e}");
            }
        }
    }

    /// The trackside screen: this circuit's best laps (`lbShow`).
    pub(super) fn update_board(&mut self) {
        let (Some(view), Some(circuit)) = (&mut self.scenery, &self.circuit) else {
            return;
        };
        let names = &self.ui.settings.names;
        let list = self.ui.records.list(&circuit.track.id, None);
        let rows: Vec<BoardRow<'_>> = list
            .iter()
            .take(8)
            .map(|e| {
                let id = e.record.car.as_str();
                let default = || {
                    VehicleId::ALL
                        .iter()
                        .find(|v| v.key() == id)
                        .map_or(id, |v| v.def().name)
                };
                BoardRow {
                    name: &e.record.name,
                    car: names.get(id).map_or_else(default, String::as_str),
                    ms: e.record.ms,
                    me: e.me,
                }
            })
            .collect();
        let texture = leaderboard(circuit.track.meta.name, &rows);
        view.set_board(&mut self.renderer.borrow_mut(), &texture);
    }
}
