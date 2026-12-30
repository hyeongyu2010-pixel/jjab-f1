//! The browser build has no updater: the page is the whole game.

use crate::store::Store;
use f1_ui::menu::{UpdateAction, UpdateView};

#[derive(Default)]
pub struct Updater;

impl Updater {
    pub fn menu_shown(&mut self) {}
    pub fn frame(&mut self, _idle: bool, _shown: bool, _view: &mut UpdateView) {}
    pub fn act(&mut self, _action: UpdateAction, _store: Option<&mut Store>) {}
    pub fn restart_due(&self) -> bool {
        false
    }
}
