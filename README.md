# Batates

Batates is a desktop pet app written in Rust with Bevy.

## Platform support

| Platform        | Status                                            | Interaction |
| --------------- | ------------------------------------------------- | ----------- |
| macOS           | Working                                           | Full        |
| Windows         | Builds and is lint-clean; not yet run on hardware | Full        |
| Linux (Wayland) | Working on a single output, at scale 1            | Pet-only    |
| Linux (X11)     | Not supported                                     | -           |

Interaction comes in two tiers, because the platforms genuinely differ:

- **Full** - clicking bare desktop sends the nearest pet walking there, as well
  as hovering, clicking, dragging and double-clicking the pet itself. This needs
  the global cursor position, which macOS and Windows provide.
- **Pet-only** - interaction with the pet itself, plus autonomous wandering.
  Wayland cannot report the pointer outside your own surface, so click-to-summon
  is impossible there by design, not by omission.

### Why GNOME is unsupported

An overlay must sit above other windows, cover the screen, and pass clicks
through except over the pet. Core Wayland permits none of those: a client cannot
raise or position itself, and cannot see the pointer outside its own surface.
The only protocol that allows it is `zwlr_layer_shell_v1`, which GNOME/Mutter
has declined to implement since 2019.

Batates checks for the protocol at startup and exits with an explanation rather
than failing obscurely. Known-working compositors: Sway, Hyprland, river, niri,
KDE Plasma 6 (KWin), COSMIC.

## Requirements

Rust 1.95 or newer (edition 2024). On Linux, the build also needs these
development packages (Debian/Ubuntu names, as used in CI): `libwayland-dev`,
`libxkbcommon-dev`, `libudev-dev`, `libasound2-dev`, `pkg-config`,
`libgtk-3-dev`, `libayatana-appindicator3-dev`, `libxdo-dev`.

## Running

```sh
cargo run
```

Quit from the tray icon, with `batates --quit`, or with Ctrl-C. Only one
instance runs at a time; a second launch refuses and tells you so.

## Configuration

Optional. Without a config file the defaults apply. See `config.example.toml`
for every option, and copy it to:

- macOS: `~/Library/Application Support/com.batates.batates/config.toml`
- Linux: `~/.config/batates/config.toml`
- Windows: `%APPDATA%\batates\batates\config\config.toml`

Or point at any file with `$BATATES_CONFIG`.

An unknown key or an invalid value is an error with a line number, not a
silently ignored setting.

### Debugging interaction

If clicking the pet does not work, turn on the overlay:

```toml
[debug]
overlay = true
```

Green is the clickable box, red is where the app believes your cursor is. A gap
between the crosshair and your real pointer is a coordinate bug.

## Pets

Five pets are built in: `tato`, designed by YosefAhab, and the frogs `felix`,
`finn`, `floyd` and `frank`, drawn by Ray (WAIBU).
List the ones you want in your [config](#configuration) and restart Batates.
Repeat a name to get more of that pet:

```toml
[app]
pets = ["tato", "finn", "finn"]
```

A pet that cannot be loaded is skipped with a warning. If none can be loaded,
you get Tato.

### Make your own

A pet is a folder with a `sheet.png` and a `pet.toml`. The folder's name is the
pet's name. Put it in the pets folder for your platform:

- macOS: `~/Library/Application Support/com.batates.batates/pets/`
- Linux: `$XDG_DATA_HOME/batates/pets/` (default `~/.local/share/batates/pets/`)
- Windows: `%APPDATA%\batates\batates\data\pets\`

Your own pet wins over a built-in pet with the same name.

The sheet is a grid of equal frames, with one animation per row. Draw the pet
facing right; it is flipped when it walks left. You choose the animations, their
names, and how they follow each other:

```toml
frame_size = [64, 64]
fps = 8

[animations.idle]
row = 0
frames = 8
duration = [3, 10]
next = { stroll = 3, sip_coffee = 1 }

[animations.stroll]
row = 1
frames = 8
speed = 96
next = { idle = 1 }

[animations.sip_coffee]
row = 2
frames = 6
once = true
next = { idle = 1 }

[animations.panic]
row = 3
frames = 4

[on]
start = "idle"
drag = "panic"
click = "sip_coffee"
summon = "stroll"
```

| Setting      | Meaning                                                               |
| ------------ | --------------------------------------------------------------------- |
| `frame_size` | Width and height of one frame, in pixels                              |
| `fps`        | Frames per second, 1 to 30, default 12. An animation can set its own  |
| `row`        | The animation's row on the sheet, counted from 0 at the top           |
| `frames`     | How many frames the row holds                                         |
| `next`       | What can follow. An animation with a bigger number is picked more often |

An animation ends in one way, so use only one of these:

| Setting              | The animation ends when                                       |
| -------------------- | ------------------------------------------------------------- |
| `duration = [3, 10]` | a random time in this range has passed, in seconds (default)  |
| `once = true`        | its last frame has played                                     |
| `speed = 96`         | the pet arrives. This makes it walk, in points per second     |

`[on]` says which animation each event starts:

| Event                   | When                                                       |
| ----------------------- | ---------------------------------------------------------- |
| `start`                 | the pet appears (required)                                 |
| `drag`                  | you drag the pet (required). It lasts until you drop it, so it has no ending and no `next` |
| `drop`                  | you let go. Without it, the `start` animation plays        |
| `click`, `double_click` | you click the pet. Without them, it does not react         |
| `summon`                | you click the bare desktop. It needs an animation with `speed` |

A pet that could get stuck is rejected at load, and so is a misspelled setting.

To build the sheet and a starter `pet.toml` from a folder of
`<animation>_<frame>.png` files, you need Python with Pillow:

```sh
python3 scripts/make_sprite.py <frames-dir> --out <pet-dir>
```

## Development

```sh
cargo test
cargo clippy --all-targets
cargo fmt --all
```

The app is structured as Bevy plugins in `src/`. The codebase splits into pure
logic and plumbing:

- `src/core/` - gameplay as pure functions. No windowing, no OS calls, no
  wall-clock time, no `cfg(target_os)`. This is what the tests cover.
- `src/platform/` - the window and the pointer, one backend per platform.
- `src/pet.rs` - Bevy systems moving data between the two.
- `src/config/`, `src/kind/` - parsing and validating files into typed values.
- `src/shell/` - the tray icon, single-instance IPC (`--quit`) and shutdown.

`packaging/` holds the macOS `Info.plist` and the Linux `.desktop` file, and
`examples/wayland_transparency_probe.rs` is a standalone probe for the Wayland
overlay's transparency.

## Known issues

- The Wayland overlay only spans the first output it binds to; a second
  monitor is neither covered nor rendered onto.
- The Wayland overlay does not react to monitor hotplug or resize: its surface
  is sized once at startup.
- The Wayland overlay assumes `wl_output` scale 1. A fractionally- or
  integer-scaled display will render the pet at the wrong size relative to
  everything else on screen.
- The Wayland overlay's offscreen render target is always full output
  resolution, which can fail to allocate under GPU memory pressure (seen in
  practice with ~600 MiB of VRAM free on a 6 GiB card). A pet overlay does not
  need a full-resolution buffer; this is unoptimized, not fundamental.
- The Windows build is compile-checked but has not been run on real hardware.
- Releases are unsigned. macOS requires
  `xattr -dr com.apple.quarantine /Applications/Batates.app` on first launch.

## License

- The code is [MIT](LICENSE).
- Tato, the app icon and `scripts/draw_tato.py` are
  [CC BY-NC-ND 4.0](assets/pets/tato/LICENSE): you may share them unchanged and
  for free, with credit to YosefAhab.
- Felix, Finn, Floyd and Frank are MIT, by Ray (WAIBU).
