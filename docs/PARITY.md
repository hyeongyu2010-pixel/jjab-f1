# Parity with the original

What a player can see and do, checked against the original's sources
(`main.js`, `ui.js`, `bigmap.js`, `audio.js`, `fx.js`, `input.js`).

States: **ok** (same), **partial** (works, with the noted difference),
**missing**. "Same" means no difference that affects play, not equal decimals.

Not counted as differences: the online leaderboard, WebRTC, touch controls,
clouds, the added warm-up lap and tyre model (compare with `tyre_sim` off).

How it was checked:

- Driving, AI, race control, walking, stealing, towing, ropes, flying, FSD and
  pit service: `cargo test -p f1-core --test world_parity` replays identical
  inputs through both complete worlds (31 scenarios, including an F1 car, a
  road car, a rally car and the flying car).
- Everything else: reading both sources. Cameras, effects and the HUD were not
  compared frame by frame.

## Menu and flow

| Behaviour | State | Note |
|---|---|---|
| Tabs car, track, driver, race, online, and their texts | ok | |
| Dialogs graphics, keys, sound, pause, results, cheat | ok | key dialog adds gamepad remapping |
| Loading stages | partial | two generic texts instead of the four stage names |
| Menu camera: slow orbit of the car (car and race tabs) | ok | |
| Menu camera: close-up of the driver on the driver tab | missing | |
| Menu camera: fly-over of the circuit on the track tab | missing | |
| Driver standing beside the car in the menu | partial | `WorldView::stage_driver` exists; the game does not call it yet |
| Pause, resume, restart, back to menu, pause on focus loss | ok | |
| Quit key pressed twice | ok | |

## Race, rules and records

| Behaviour | State | Note |
|---|---|---|
| Modes grand prix, time attack, free; 2 players on one keyboard | ok | |
| Start lights, beeps, random delay, "출발" | ok | |
| Messages for events and their durations | ok | |
| Laps, sectors, invalid laps, finish, results after 4.2 s | ok | |
| Personal best per circuit and car | ok | |
| Local leaderboard (many records, names, "리더보드 N위", leader on the lap panel) | missing | only the personal bests are listed; `f1_core::board` is not used |
| Trackside leaderboard screen | partial | shows the personal bests |
| Pit service, tyre choice, damage, lost wheels | ok | |
| God mode, cheat car (keys, chat, button) | partial | typing the code into the driver name does nothing |
| Chat commands for autopilot | ok | |

## Cameras

| Behaviour | State | Note |
|---|---|---|
| Chase, far chase, T-cam, cockpit, nose, TV; order and split-screen skip | ok | |
| Speed, boost and nitro field of view; shake; TV depth of field | ok | |
| Look back, orbit drag, return to centre, gamepad look | ok | |
| Walking camera and ground clamp | ok | |
| Mouse wheel zoom on foot | missing | |
| Mouse look on foot with the pointer locked | missing | dragging works |
| Camera shake when the tow hook is fired | missing | |
| Fade while towed, in split screen | partial | both halves fade; only the towed player's should |

## HUD

| Behaviour | State | Note |
|---|---|---|
| Board, lap panel, start lights, messages | ok | leader record missing, see above |
| Speed, gear, rev lights, ERS and flight bar, tags, damage map | ok | |
| Drift meter, steering bar, prompts, FPS, hide HUD | ok | |
| Minimap and big map with autopilot target and route | ok | |
| Name tags and chat feed on LAN | ok | not tried with two machines in this audit |

## World and effects

| Behaviour | State | Note |
|---|---|---|
| Circuit surroundings, start lights, autopilot beacon, guide line | ok | |
| Smoke, dust, sparks, skid marks, exhaust, nitro, thrusters | ok | by source; not compared frame by frame |
| Debris, detached wheels, damage shading | ok | |
| Tow truck and its winch cable, ropes, hook marker | ok | |
| Drivers on foot | ok | |
| Pit crew along the pit wall (not in time attack) | ok | |
| Reflections on the player's car | ok | |

## Sound

| Behaviour | State | Note |
|---|---|---|
| Engines (own and four nearest), tyres, wind, kerbs, gravel, crowd | ok | synthesis has its own tests |
| One-shot sounds of every event, gear changes, volume, mute | ok | |
