# Batates

Batates puts small animated pets on your desktop. They walk along the bottom of
the screen, and you can click them, drag them and drop them.

## Platform support

| Platform        | Status                                          |
| --------------- | ----------------------------------------------- |
| macOS           | Supported                                       |
| Linux (Wayland) | Supported on compositors with `wlr-layer-shell` |
| Windows         | Experimental: it compiles, but nobody has run it |
| Linux (X11)     | Not supported                                   |

Clicks on a pet go to the pet. Clicks next to it, even in a gap in the drawing,
go to the window below.

A click anywhere else calls the nearest pet, and a double click makes Tato run. This does not work with a finger on
macOS, or at all on Linux: there the system does not tell an app about touches or
clicks outside its own window.

The tray menu has switches for that, for pets that walk around by themselves, and
for starting Batates at login:

- On macOS this needs version 13 or newer, and the app in your Applications folder.
- On Linux it uses the XDG autostart folder, which KDE Plasma reads. Sway, Hyprland
  and other plain compositors do not, so add Batates to their own config there. For
  Sway that is the line `exec batates`.

The pets live on one screen: the one with the menu bar on macOS, the primary one
on Windows, and the one the compositor picks on Linux.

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
development packages (Debian/Ubuntu names, as used in CI): `pkg-config`,
`libgtk-3-dev`, `libayatana-appindicator3-dev`, `libxdo-dev`.

## Running

```sh
cargo run
```

Quit from the tray icon, with `batates --quit`, or with Ctrl-C. Only one
instance runs at a time; a second launch refuses and tells you so.

`batates --play guitar` makes the pets on screen play one of their animations, for
example when a build is done: `cargo build && batates --play guitar`. The names are in
the pet's `pet.toml`.

## Configuration

Optional. Without a config file the defaults apply. See `config.example.toml`
for every option, and copy it to:

- macOS: `~/Library/Application Support/com.batates.batates/config.toml`
- Linux: `~/.config/batates/config.toml`
- Windows: `%APPDATA%\batates\batates\config\config.toml`

Or point at any file with `$BATATES_CONFIG`.

An unknown key or an invalid value is an error with a line number, not a
silently ignored setting.

## Pets

Two pets are built in: `tato`, designed by YosefAhab, and the frog `finn`, drawn by
Ray (WAIBU).
Add and remove them from the tray menu, which saves your choice in the
[config](#configuration). You can also list them there yourself. Repeat a name to
get more of that pet:

```toml
[app]
pets = ["tato", "finn", "finn"]
```

A pet that cannot be loaded is skipped. The tray menu shows what is wrong with it.
If none can be loaded, you get Tato.

### Get more

"Add pet > Get more pets" in the tray menu lists the pets that people share in
[batates-pets](https://github.com/yosefahab/batates-pets). "Refresh list" loads the
list, and a click on a pet downloads it into your pets folder. Batates only goes
online for these two.

To share your own pet, add it there.

### Make your own

1. Pick "Add pet > Create your own pet" in the tray menu. It copies a simple pet into your pets
   folder and opens it.
2. Rename the folder. Its name is the pet's name.
3. Draw over the images, and change `pet.toml` if you want other animations.
4. Restart Batates and add your pet from the tray menu.

The pets folder is at:

- macOS: `~/Library/Application Support/com.batates.batates/pets/`
- Linux: `$XDG_DATA_HOME/batates/pets/` (default `~/.local/share/batates/pets/`)
- Windows: `%APPDATA%\batates\batates\data\pets\`

Your own pet wins over a built-in pet with the same name.

Each animation shows one PNG image, which has the animation's name, such as
`idle.png`, unless the animation names another one with `image`. An image is a row of 1 to 64 frames of 96x96 pixels, played from left to right. Most pixel
art editors can export this as a horizontal strip.

Draw the pet facing right, with its feet on the bottom edge. It is flipped when it
walks left. Leave the rest of the frame transparent: only what you draw can be
clicked.

You choose the animations, their names, and how they follow each other:

```toml
fps = 8

[animations.idle]
duration = [3, 10]
next = { stroll = 3, sip_coffee = 1 }

[animations.stroll]
speed = 32
next = { idle = 1 }

[animations.sip_coffee]
once = true
next = { idle = 1 }

[animations.panic]

[on]
start = "idle"
drag = "panic"
click = "sip_coffee"
summon = "stroll"
```

| Setting         | Meaning                                                                 |
| --------------- | ----------------------------------------------------------------------- |
| `fps`           | Frames per second, 1 to 30, default 12. An animation can set its own    |
| `author`        | Your name. Only needed at the top of a pet that you share               |
| `next`          | What can follow. An animation with a bigger number is picked more often |
| `image = "run"` | Show `run.png`. Several animations can show the same image              |

An animation ends in one way, so use only one of these:

| Setting              | The animation ends when                                          |
| -------------------- | ---------------------------------------------------------------- |
| `duration = [3, 10]` | a random time in this range has passed, in seconds (default)     |
| `once = true`        | its last frame has played                                        |
| `speed = 32`         | the pet arrives. This makes it walk, in drawn pixels per second  |
| `rise = 24`          | the pet is at a random height. It goes straight up this fast     |

A walk goes to a random place. Add `to = "edge"` to send it to the left or right
edge of the screen, until the drawing touches it. The animation that follows touches
the edge too, so a `rise` after such a walk climbs it.

A pet that has risen falls as soon as an animation starts that is for the floor. It
plays that animation when it has landed. Add `air = true` to an animation that it can
also play up there, such as a balloon that pops.

To keep the feet from sliding, count how many pixels a foot on the ground moves
back per frame. Multiply that by the frames per second to get the `speed`.

`[on]` says which animation each event starts:

| Event                   | When                                                         |
| ----------------------- | ------------------------------------------------------------ |
| `start`                 | the pet appears (required)                                   |
| `drag`                  | you drag the pet, and while it falls (required). It has no ending and no `next` |
| `drop`                  | the pet lands. Without it, the `start` animation plays       |
| `crash`                 | the pet lands after you let go of it high up. Without it, `drop` plays |
| `slam`                  | you drag the pet into the left or right edge fast. It falls, and this plays when it lands |
| `throw`                 | you let go of the pet while you move it fast. This plays while it flies and bounces, and has no ending and no `next`. Then `slam` plays, or else `crash`. Without it, the pet drops |
| `shake`                 | you shake the pet. This replaces `drag` until it lands, and has no ending and no `next` |
| `shake_drop`            | the pet lands after you shook it                             |
| `squash`                | another pet falls on the head of this one                    |
| `click`, `double_click` | you click the pet. Without them, it does not react           |
| `annoy`                 | you click the pet five times in a row. It names several animations, like `next`, such as `annoy = { shout = 2, cry = 1 }`. The pet ignores clicks until this ends |
| `summon`                | you click somewhere else. It needs an animation with `speed` |
| `double_summon`         | you double-click somewhere else. It also needs `speed`. Without it, the pet answers with `summon` |
| `meet`                  | the pet comes face to face with another one. It cannot use `speed` or `rise` |

Two pets meet when both have a `meet` animation and one walks up to the other. They
stop where the furthest points of their drawings touch. Draw the hand 39 pixels
above the bottom edge, in frames 4 to 6 at 10 frames per second, and it also fits
Tato's high five. Each pet then waits a minute before it meets another.

A thrown pet that flies into another one drops, and sends the other one flying if it has
a `throw` animation.

A pet that could get stuck is rejected, and so is a misspelled setting. The tray menu
shows an image that no animation uses. `batates --check <folder>` checks a pet without
starting it.

## Development

```sh
cargo test
cargo clippy --all-targets
cargo fmt --all
```

`$BATATES_GALLERY` replaces the address that shared pets come from, to try out a copy
of `batates-pets`.

The codebase splits into pure logic and plumbing:

- `src/core/` - the pets and everything that happens to them. No windowing, no OS
  calls, no wall-clock time, no `cfg(target_os)`. Most tests cover this.
- `src/platform/` - the window, the drawing and the pointer, one backend per
  platform.
- `src/app.rs` - connects the two with the tray and the config.
- `src/config/`, `src/kind/` - parsing and validating files into typed values.
- `src/shell/` - the tray icon, downloading pets, starting at login, and the requests
  to quit.

`packaging/` holds the macOS `Info.plist` and the Linux `.desktop` file.
`scripts/` holds the programs that draw Tato and the starter pet.

## Known issues

- Releases are unsigned. macOS requires
  `xattr -dr com.apple.quarantine /Applications/Batates.app` on first launch.

## License

- The code is [MIT](LICENSE).
- Tato, the app icon and `scripts/draw_tato.py` are
  [CC BY-NC-ND 4.0](assets/pets/tato/LICENSE): you may share them unchanged and
  for free, with credit to YosefAhab.
- Finn is MIT, by Ray (WAIBU).
- The starter pet and `scripts/draw_starter.py` are
  [CC0](https://creativecommons.org/publicdomain/zero/1.0/): use them for
  anything.
