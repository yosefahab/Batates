# Batates

![Tato and Finn are thrown, dropped and clicked too often](docs/demo.gif)

Small animated pets that live at the bottom of your screen. They walk, nap, play the
guitar and run into walls, and you can throw them around.

## Install

Download the newest version from the
[releases](https://github.com/yosefahab/Batates/releases).

- **macOS:** open the `.dmg` and drag Batates into your Applications folder. The app is
  not signed, so macOS blocks it until you run this once:

  ```sh
  xattr -dr com.apple.quarantine /Applications/Batates.app
  ```

- **Linux:** unpack the `.tar.gz` and run `./batates`. See [where it
  works](#where-it-works) first.

Everything is in the tray icon: add and remove pets, stop them from walking around, and
quit.

## Play with them

| Do this                            | And Tato                                      |
| ---------------------------------- | --------------------------------------------- |
| Click or double-click him          | waves or hops                                 |
| Click him five times in a row      | loses his patience                            |
| Drag him and let go from high up   | lands on his butt                             |
| Throw him                          | tumbles, bounces and sees birds               |
| Throw him at another pet           | knocks it away                                |
| Slam him into the edge             | sees birds too                                |
| Shake him                          | gets dizzy                                    |
| Drop another pet on his head       | is flat for a moment, and then angry          |
| Click or double-click elsewhere    | walks or runs there (macOS, not with a finger) |

Or let a program do it. The names of the animations are in the pet's `pet.toml`.

```sh
/Applications/Batates.app/Contents/MacOS/batates --play guitar  # macOS
./batates --play guitar                                         # Linux
```

## More pets

Tato and the frog Finn are built in. "Add pet > Get more pets" in the tray menu shows
the pets that people share in [batates-pets](https://github.com/yosefahab/batates-pets).
Batates only goes online when you click "Refresh list" or a pet there.

You can also [draw your own](docs/pets.md): a few PNG images and a small text file, no
code.

## Where it works

| Platform        | Status                                                            |
| --------------- | ----------------------------------------------------------------- |
| macOS           | Supported                                                         |
| Linux (Wayland) | Supported on Sway, Hyprland, river, niri, KDE Plasma 6 and COSMIC |
| Windows         | Experimental: it compiles, but nobody has run it                  |

GNOME and X11 are not supported. Batates needs the Wayland protocol
`zwlr_layer_shell_v1` to stay above other windows, and GNOME does not have it.

"Start at login" needs macOS 13 or newer. On Linux it uses the XDG autostart folder,
which Sway and Hyprland do not read, so start `batates` from their own config there.

## Settings

The tray menu is enough for most. [`config.example.toml`](config.example.toml) lists
every setting, such as the size of the pets, and says where to put the file.

## Build it yourself

You need Rust 1.95 or newer. On Linux you also need `pkg-config`, `libgtk-3-dev`,
`libayatana-appindicator3-dev` and `libxdo-dev` (Debian and Ubuntu names).

```sh
cargo run --release
cargo test
```

`src/core/` holds the pets and everything that happens to them, without any windows or
system calls. `src/platform/` holds one window backend per platform. `$BATATES_GALLERY`
replaces the address that shared pets come from.

## License

- The code is [MIT](LICENSE).
- Tato, the app icon, `docs/demo.gif` and `scripts/draw_tato.py` are
  [CC BY-NC-ND 4.0](assets/pets/tato/LICENSE): you may share them unchanged and
  for free, with credit to YosefAhab.
- Finn is MIT, by Ray (WAIBU).
- The starter pet and `scripts/draw_starter.py` are
  [CC0](https://creativecommons.org/publicdomain/zero/1.0/): use them for
  anything.
