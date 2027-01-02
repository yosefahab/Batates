# Make your own pet

1. Pick "Add pet > Create your own pet" in the tray menu. It copies a simple pet into
   your pets folder and opens it.
2. Rename the folder. Its name is the pet's name.
3. Draw over the images, and change `pet.toml` if you want other animations.
4. Restart Batates and add your pet from the tray menu.

The pets folder is at:

- macOS: `~/Library/Application Support/com.batates.batates/pets/`
- Linux: `$XDG_DATA_HOME/batates/pets/` (default `~/.local/share/batates/pets/`)
- Windows: `%APPDATA%\batates\batates\data\pets\`

Your own pet wins over a built-in pet with the same name.

To share your pet, add it to
[batates-pets](https://github.com/yosefahab/batates-pets#share-yours).

## The images

Each animation shows one PNG image, which has the animation's name, such as
`idle.png`, unless the animation names another one with `image`. An image is a row of
1 to 64 frames of 96x96 pixels, played from left to right. Most pixel art editors can
export this as a horizontal strip.

Draw the pet facing right, with its feet on the bottom edge. It is flipped when it
walks left. Leave the rest of the frame transparent: only what you draw can be
clicked.

## The animations

You choose the animations, their names, and how they follow each other in `pet.toml`:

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

## The events

`[on]` says which animation each event starts. Only `start` and `drag` are required.

| Event                   | When                                                         |
| ----------------------- | ------------------------------------------------------------ |
| `start`                 | the pet appears                                   |
| `drag`                  | you drag the pet, and while it falls. It has no ending and no `next` |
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

## Check it

A pet that could get stuck is rejected, and so is a misspelled setting. The tray menu
shows an image that no animation uses. `batates --check <folder>` checks a pet without
starting it.
