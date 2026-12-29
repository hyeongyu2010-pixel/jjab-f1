# Paint (도색)

A player's own paint per vehicle, free of charge. Without one a car looks as
before. A paint shop uses three things:

- `f1_core::paint::Paint`: main, second and accent colour, optional rim and
  brake caliper colour, `finish`, `pattern`, `glass` (indices into `FINISHES`,
  `PATTERNS`, `GLASS`). `Paint::new(["#rrggbb"; 3])` is plain gloss.
- `World::repaint(car_index, Some(paint))` paints a car now (`None` undoes it).
  `WorldView` builds the car again on the next draw.
- `Settings::paint` (1P) and `Settings::two.paint` (2P), keyed by
  `VehicleId::key()`: what is kept between runs. Put the bought paint there too.

A paint reaches a race through `Pilot::paint` into `Entry::paint`, and LAN
players through their profile. The gold cheat car ignores it.
