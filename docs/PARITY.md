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
- Same-moment captures of both games (tyre simulation off, clear weather, the
  port driven by `--script`): menu tabs, leaderboard, race start, the six
  cameras, drift, off-road dust, flight, damage, walking, big map, tow call,
  split screen, pause and results. Differences found there are fixed; random
  race starts and AI mean positions and lap times differ between any two runs.
- Port only, checked by the same scripts: the pointer is released by the big
  map, Esc, focus loss and getting into a car; restart from the pause and the
  results screen starts a new grid.
- Not captured: loading stages, the tow truck close up, a real mouse and
  gamepad, LAN. Everything not listed rests on reading both sources.

## Sky and light

The original's sky code marches cumulus clouds, but on Direct3D 11 (the
default of Chrome, Edge and Firefox on Windows) the texture reads inside that
loop return nothing: the sky readback holds no cumulus, headed or headless, in
the first and second race. With `textureLod` or a Vulkan backend about half of
it is cloud. The port matches what Windows players see: thin cirrus only, in
the sky and the ambient light (`Look::cumulus` turns the layer on; the cloudy
off-road weathers use it). Players of the original on other systems may see
clouds and a brighter shade. (One Ultra run out of many did show them; it did
not happen again.)

With the clouds equal, captures at all five quality levels on Monza, and on
Spa, Red Canyon and the forest, agree within 2 levels (of 255) in the sky and
sunlit road. Deep shade in the port is 2 to 8 levels darker; the cause is not
found.

## Menu and flow

| Behaviour | State | Note |
|---|---|---|
| Tabs car, track, driver, race, online, and their texts | ok | |
| Dialogs graphics, keys, sound, pause, results, cheat | ok | key dialog adds gamepad remapping |
| Loading stages | ok | |
| Menu camera: slow orbit of the car (car and race tabs) | ok | |
| Menu camera: close-up of the driver on the driver tab | ok | |
| Menu camera: fly-over of the circuit on the track tab | ok | |
| Driver standing beside the car in the menu | ok | |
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
| Local leaderboard (many records, names, "리더보드 N위", leader on the lap panel) | ok | saved on this computer only |
| Trackside leaderboard screen | ok | |
| Pit service, tyre choice, damage, lost wheels | ok | |
| God mode, cheat car (keys, chat, button, driver name) | ok | |
| Chat commands for autopilot | ok | |

## Cameras

| Behaviour | State | Note |
|---|---|---|
| Chase, far chase, T-cam, cockpit, nose, TV; order and split-screen skip | ok | |
| Speed, boost and nitro field of view; shake; TV depth of field | ok | |
| Look back, orbit drag, return to centre, gamepad look | ok | |
| Walking camera and ground clamp | ok | |
| Mouse wheel zoom on foot | ok | |
| Mouse look on foot with the pointer locked | ok | not tried by hand |
| Camera shake when the tow hook is fired | ok | |
| Fade while towed, in split screen | ok | |

## HUD

| Behaviour | State | Note |
|---|---|---|
| Board, lap panel, start lights, messages | ok | |
| Speed, gear, rev lights, ERS and flight bar, tags, damage map | ok | |
| Drift meter, steering bar, prompts, FPS, hide HUD | ok | |
| Minimap and big map with autopilot target and route | ok | |
| Name tags and chat feed on LAN | ok | not tried with two machines in this audit |

## World and effects

| Behaviour | State | Note |
|---|---|---|
| Circuit surroundings, start lights, autopilot beacon, guide line | ok | |
| Smoke, dust, sparks, skid marks, exhaust, nitro, thrusters | ok | compared in captures |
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
