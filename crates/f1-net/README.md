# f1-net

LAN multiplayer for up to 8 players over `engine::net`. Rooms are found by
multicast or joined by address. The host is in the middle: it owns the lobby,
the grid, the start and the results, and passes on the others' snapshots. No
Internet play, no WebRTC, no play with the web version.

## Use

```rust
let mut net = Net::new(Config::default(), profile); // profile: NetProfile
let mut ui_backend: &mut dyn LanBackend = &mut net; // menus: host, join, chat...
```

Every frame call `net.poll(now_ms)` (a clock that never goes back), in menus
too, and handle the events:

| event | do |
| --- | --- |
| `Start(RaceStart { setup, cfg })` | build track `cfg.track`, apply `cfg.laps`, `cfg.grip`, `cfg.god`; `World::new_net(.., setup)`; then `net.loaded()` |
| `Results(rows)` | show the host's finishing order |
| `Chat(line)` | show it in the race feed |
| `RaceEnded` | back to the lobby |
| `HostLeft` | back to the menu (`LanBackend::notice` says why) |

While racing:

```rust
net.advance(&mut world, real_dt); // seconds since the last call
// about every 40 ms:
net.send_snapshot(&world.snap());
// host only, once:
if world.net_warmup_done() { net.warmup_done(); }
```

Other calls:

- `set_profile` when the player's name, car or look changes.
- The warm-up lap and tyre model are part of the room settings (`NetCfg`),?
  chosen by the host and shown to guests.
- `loaded()` after building the scene. The start is 900 ms after all are loaded
  (or 45 s; with a warm-up lap, after `warmup_done`, at most 10 minutes).
- `leave_race()`: back to the lobby; from the host it ends the race for all.
- `report_results(rows)`: host only.
- `shared_now()`: the host's clock, which `NetRace::go` refers to.

## Protocol

Version `VERSION`; other versions neither list nor reach each other. Lobby
messages are JSON on the ordered channel, cut into chunks; when the engine's
queue is full they wait and are sent later. Pings and snapshots (binary, split
when larger than one message) use the latest-only channel, where a lost part is
replaced by the next snapshot. The clock is measured from the quickest pings.

Everything received is checked: sizes are bounded, numbers must be finite or are
clamped, unknown ids fall back to defaults, and a peer that sends nonsense is
disconnected. There is no authentication or encryption: it is meant for a home
network. A silent peer is dropped after the engine's 6 s.

A player who joins during a race starts without a grid slot.

`Config` with `Discovery::local()` runs everything on one machine; see
`tests/lan.rs`.
