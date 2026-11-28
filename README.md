# OpenDC

An open source data center building game with low-pixel isometric art, written in
Rust for Linux (x86-64), macOS (Apple Silicon) and Windows (x86-64).

Design servers part by part, build a campus, rack and cable your hardware, keep
it powered and cooled, and take on client contracts. The whole game is meant to
be moddable.

> **Status: early development.** You can build a campus: buy land, lay floors,
> put up walls and doors, run cable trays, and order power and internet
> connections, and design servers and have them delivered. There are no racks or
> contracts yet, nothing earns money and games cannot be saved. All prices are placeholders. See the
> [roadmap](docs/ROADMAP.md) and [design](docs/DESIGN.md).

OpenDC is not affiliated with [atlarge-research/opendc](https://github.com/atlarge-research/opendc),
a datacenter research simulator with the same name. It is also not affiliated with
the game *Dead Sector*, which is one of its inspirations.

## Building

When the game opens, pick how to begin: a small room with savings, or empty land
with a large loan. The game starts paused; you can build while paused.

- **Build** (`G`): choose land, flooring, a wall, a door or a cable tray, then
  click or drag on the map. The cost, or the reason it cannot be done, shows
  before you let go. Floors and land fill a rectangle. Walls follow a straight
  drag or outline a rectangle, and a single click takes the nearest tile edge.
  Trays follow an L-shaped path. On a tall wall, point at its base.
- **Remove** (`X`): the same tools take things away and refund what you paid.
  Things that came with your start were free, so removing them returns nothing.
- **Utilities** (`U`): compare providers, choose a plan, then click a plain
  outside wall where the line should come in. A trench is dug to the road.
  Installation takes game days, and express costs more where it is offered. The
  Connections tab changes plans, cancels orders and disconnects.

Building takes game time. Your builders drive up and work through the jobs one
by one, so a big extension takes a while; unfinished work looks see-through and
the Build window shows what is left. You can place orders while paused, and the
work happens once time runs. Cancelling or removing is instant.

For a connection, survey stakes mark the trench during the wait. Near the end the
provider's crew arrives, digs from the street, fits the cabinet and fills the
trench in. A connection waits until its wall and the floor behind it are built.

Every crew and delivery pulls into the lane beside the road. Trucks take turns
at the front spot to let people out and unload, then move up to park, so when
several arrive at once the ones behind wait, and so does their work. Workers use
your doors to get around.

### Servers

Open **Servers** (`V`).

- **Designs** lists your saved designs and a few ready-made ones. Order them as
  they are, or edit or copy them.
- **Builder:** pick a case, then a board that goes in it, then the other parts.
  Click a slot in the picture of the server, or a category button, to see parts
  for it. A processor's cooler is the square rim around it: click the middle for
  the processor and the rim for the cooler. Parts that cannot work there are greyed out and say why (rest the
  pointer on one to read it all). Choosing a part shows what it would change.
  **Compare** holds a part so you can see it beside another. **Fill free** puts
  it in every empty slot that takes it. The tabs under the picture list problems
  and warnings, and the server's figures.
- **Orders:** designs cost nothing; ordering one pays for its parts. A truck
  brings the servers after hours or days, depending on the slowest part, and
  they wait in storage until racks arrive in a later version. You can cancel
  until then.

Floored tiles count as indoors. Trays only go indoors, and under-floor trays need
a raised floor.

## Controls

The toolbar along the top does most of this too; rest the pointer on a button to
see what it does. Drag a window by its title bar. Settings are not saved yet.

| Input | Action |
|---|---|
| `Space` | Pause or resume |
| `1` / `2` / `3` | Normal, 3x or 10x speed |
| Left click or drag on the map | Use the chosen tool |
| `G` | Build window |
| `U` | Utilities window |
| `V` | Servers window |
| `X` | Switch between building and removing |
| `B` | Parts catalog |
| `M` | Mods report |
| `O` | Settings |
| Right or middle drag, `WASD`, arrow keys | Pan; a right click during a tool drag cancels it |
| Mouse wheel, trackpad scroll, `+` / `-` | Zoom; over a list, the wheel scrolls it |
| `Q` / `E` | Rotate the view |
| `C` | Walls: cutaway, full height, hidden |
| `N` | Day and night tint on or off |
| `Home` | Reset the view |
| `Esc` | Cancel a drag, else put the tool away, else close the front window (quit from Settings or close the game window) |

## Download a test build

Open the latest successful run on the
[Actions page](https://github.com/AntiSyntax0/OpenDC/actions/workflows/ci.yml)
and download the artifact for your system. You must be signed in to GitHub.

The builds are not signed by a registered developer, so your system will warn you.
Only bypass the warning for a build you downloaded from this repository.

- **macOS:** unzip, then unpack the `.tar.gz`. Try to open `OpenDC.app` once, then
  go to *System Settings → Privacy & Security* and choose *Open Anyway*. Or, in
  Terminal, run `xattr -dr com.apple.quarantine OpenDC.app`.
- **Windows:** unzip and run `OpenDC\opendc.exe`. If SmartScreen appears, choose
  *More info → Run anyway*. A console window with log messages opens too.
- **Linux:** unpack the `.tar.gz` and run `./opendc`.

Keep the `mods` folder where it is; the game needs it.

## Mods

The base game is itself a mod, in [`mods/base`](mods/base). You can write mods
that add or change content or repaint the art, and check them with
`--check-mods`; see the [modding guide](docs/MODDING.md). There is no user mods
folder or mod manager yet.

## Build from source

Install [Rust](https://rustup.rs); `rust-toolchain.toml` selects the version. On
Windows you also need the Visual Studio C++ build tools, and on macOS the Xcode
command line tools. On Ubuntu or Debian:

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-0 \
    libx11-dev libxcursor-dev libxrandr-dev libxi-dev libwayland-dev libvulkan1 \
    mesa-vulkan-drivers
```

Then:

```sh
cargo run --release
cargo run --release -- --headless --screenshot shot.png
cargo run --release -- --start base:start/starter_room --commands docs/examples/campus.toml
cargo run --release -- --check-mods
cargo run -p spritegen   # redraw the base sprites
cargo test --workspace
```

Run with `--help` for all options.

## License

- Code and base game data: [GPL-3.0-or-later](LICENSE).
- Art and audio made for OpenDC, including sprites generated by its code:
  [CC BY-SA 4.0](LICENSE-ASSETS).
- Mods that contain only their own data, art and scripts may use any license their
  authors choose. Material copied from OpenDC keeps its original license.
