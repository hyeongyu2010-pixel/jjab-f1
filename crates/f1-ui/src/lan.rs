//! What the LAN screens need from a network layer. The UI has no networking;
//! `f1-net` implements [`LanBackend`] later.

pub const MAX_PLAYERS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    /// Passed back to [`LanBackend::join`].
    pub id: String,
    pub name: String,
    pub host: String,
    pub track: String,
    pub free: bool,
    pub players: usize,
    pub racing: bool,
    /// Set when the room runs another version of the game, which cannot be
    /// joined: whether that one is the newer.
    pub newer: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub name: String,
    pub color: String,
    pub car: String,
    pub me: bool,
    pub host: bool,
    pub ready: bool,
    pub racing: bool,
    pub ping_ms: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lobby {
    pub name: String,
    /// Addresses to tell friends, when hosting.
    pub address: String,
    pub members: Vec<Member>,
    pub cfg: crate::settings::NetCfg,
    /// Track id of the room.
    pub track: String,
    pub am_host: bool,
    pub am_ready: bool,
    pub racing: bool,
    pub chat: Vec<Chat>,
}

pub trait LanBackend {
    /// Rooms found on the local network.
    fn rooms(&mut self) -> Vec<Room>;
    fn lobby(&self) -> Option<Lobby>;
    fn host(&mut self, nick: &str, room: &str);
    fn join(&mut self, nick: &str, id: &str);
    /// Join by address.
    fn connect(&mut self, nick: &str, address: &str);
    fn leave(&mut self);
    fn set_config(&mut self, track: &str, cfg: &crate::settings::NetCfg);
    fn set_car(&mut self, car: &str);
    fn set_ready(&mut self, ready: bool);
    /// The host starts the race for everyone.
    fn start(&mut self);
    fn say(&mut self, text: &str);
    /// A message for the player, such as a failed join; taken once.
    fn notice(&mut self) -> Option<String>;
}

/// No network: nothing is found and joining says so.
#[derive(Default)]
pub struct NoLan(Option<String>);

impl LanBackend for NoLan {
    fn rooms(&mut self) -> Vec<Room> {
        Vec::new()
    }
    fn lobby(&self) -> Option<Lobby> {
        None
    }
    fn host(&mut self, _: &str, _: &str) {
        self.0 = Some("지금은 LAN 대전을 할 수 없어요".into());
    }
    fn join(&mut self, n: &str, id: &str) {
        self.host(n, id);
    }
    fn connect(&mut self, n: &str, a: &str) {
        self.host(n, a);
    }
    fn leave(&mut self) {}
    fn set_config(&mut self, _: &str, _: &crate::settings::NetCfg) {}
    fn set_car(&mut self, _: &str) {}
    fn set_ready(&mut self, _: bool) {}
    fn start(&mut self) {}
    fn say(&mut self, _: &str) {}
    fn notice(&mut self) -> Option<String> {
        self.0.take()
    }
}
