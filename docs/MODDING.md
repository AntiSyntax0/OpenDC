# Modding OpenDC

This describes mod API **1**. It is young and may still change before the first
release.

A mod can add, change and remove content (parts, equipment, things to build,
contracts, clients, currencies and more), repaint sprites, add language files and
run scripts.

The base game in [`mods/base`](../mods/base) is an ordinary mod and the best
example of data. Two small examples come with the game, off until you turn them
on:

- [`mods/painted-walls`](../mods/painted-walls) adds three things to build, with
  sprites of their own.
- [`mods/town-fair`](../mods/town-fair) is a script.

## Installing and turning on

Put your mod, as a folder or a `.zip`, in the `mods` folder beside the game's
settings. The game makes that folder, and the **Mods** window (`M`) shows where
it is:

| System | Folder |
|---|---|
| Linux | `~/.local/share/opendc/mods` (or under `XDG_DATA_HOME`) |
| macOS | `~/Library/Application Support/OpenDC/mods` |
| Windows | `%APPDATA%\OpenDC\mods` |
| Portable copy | the `mods` folder beside the program |

A new mod is on. In the Mods window you can turn mods off and move them earlier
or later. Changes apply when the game is started again, and the window has a
button that does that (a game in play is saved to the autosave first). The
window's **Report** tab lists what loaded, what did not and why, and conflicts.
Its **Messages** tab keeps what scripts have said.

The browser demo has only the base game.

Do not edit the base mod in place: updating the game replaces it. Keep your own
mods in the folder above, which updates never touch.

## Layout

A mod is a folder, or a `.zip` of one:

```text
my_mod/
  mod.toml
  data/       any number of .toml files, in any subfolders
  lang/       en.toml and other languages
  sprites/    .png images
  blueprints/ .toml rack blueprints
  scripts/    .luau or .lua files
  music/      .ogg files for the jukebox
```

Check it like this, where `path/to/mods` contains `my_mod`. This loads your mod
with everything that comes with the game, and runs each script through two game
days:

```sh
opendc --check-mods --mods-dir path/to/mods
```

On macOS the program is inside the app: `OpenDC.app/Contents/MacOS/opendc`.

## `mod.toml`

```toml
id = "my_mod"            # lowercase letters, digits, _ and -
name = "My mod"
version = "1.0.0"
api = 1
authors = ["You"]
description = "What it does."
license = "CC-BY-4.0"

# Required mods and acceptable versions.
dependencies = { base = ">=0.1" }

# Load after these mods if they are present.
load_after = ["another_mod"]
```

## Adding content

Each table in a data file adds one entry. Write only the last part of its ID; the
loader adds your mod ID and the kind. This adds `my_mod:memory/big`:

```toml
[[memory]]
id = "big"
name = "My 512 GB module"
description = "Optional."
price = 7000
available_from = "2028-01-01"
memory_type = "base:memory_type/ddr5_rdimm"
capacity_gb = 512
speed_mt = 6400
power_mw = 15000
```

References always use full IDs. All numbers are whole numbers. Unknown fields are
errors, so spelling mistakes do not pass silently.

## Changing content

```toml
# Change some fields. Tables are merged; lists and other values are replaced.
[[patch]]
target = "base:cpu/sprig_210"
set = { price = 99 }
unset = ["description"]       # optional: remove fields

# Replace an entry completely.
[[replace]]
target = "base:socket/m17"
value = { name = "Another name" }

# Delete an entry.
[[remove]]
target = "base:nic/gbe_4"
```

Add `optional = true` to skip a change when the target does not exist, which is
useful for supporting another mod without requiring it.

Within one mod, all additions happen first, then all `replace`, then all `patch`,
then all `remove`.

## Load order, conflicts and errors

Dependencies and `load_after` mods load first. The base game always loads first.

If two mods change the same field, the later one wins and the report lists a
conflict. It is not a conflict if the later mod names the earlier one in
`dependencies` or `load_after`.

A mod with an error is left out, together with every mod that depends on it, and
the report says why. The result is checked as a whole: for example, removing a
socket that boards still use disables the mod that removed it.

## Command scripts

`--screenshot` also takes `--mods-dir`, and `--enable-mod <id>` turns an example
mod on. `--commands file.toml` applies commands to a new game, which is handy for testing
a mod's content. An entry with `wait = 90` lets 90 game minutes pass, and one
with `order`, `count` and `name` orders a ready-made server design. One with
`offer` (a ready-made plan) and `pool?` (a pool's number) puts that plan on sale.
`--commands` may be repeated to run several scripts in turn. `--design <id>` opens the server builder on one of the
ready-made designs, to check a mod's parts. See
the [building](examples/campus.toml), [racks and cabling](examples/racks.toml)
and [selling](examples/business.toml) examples. `--rack <number>` (with `--front` or `--port`) and `--show-cable <number>`
open a rack or light up a cable. Add `--advance 90` to let 90 game minutes
pass afterwards, for example to see the builders at work. This is a developer tool, not the mod
scripting API.

## Content kinds

Every entry except images and sprites has `name` and optionally `description`.

Building materials and utility plans have prices too; their fields are listed
below.

Parts for sale also have `price` (whole currency units) and may have
`available_from` and `available_until` (`YYYY-MM-DD`), `reputation` (needed to
buy it), `lead_hours` (delivery time, 8 if left out; the slowest part of a
server sets the date) and `used` (`true` marks refurbished gear, which the lists
can filter by; it changes nothing else, so give it its own price, delivery time
and figures). The first word of a part's name is taken as its maker in the Maker
filter, except for cables, breakers and power plant. Servers can only be ordered while their parts are on sale.
Suppliers will not sell a part
with a `reputation` to a company whose name is not that good yet. A part may also
name a `research` project, which the lab has to have done before it is sold. Every
`reputation` and `min_reputation` counts the points of all levels, 1,000 to a
level: `1000` unlocks at level 2, `3000` at level 4, and `250` partway through
level 1. A whole number of thousands is best, since a level is never lost but
points within it can be.

Units are in field names: `_w` watts, `_mw` milliwatts, `_gb` gigabytes, `_tbw`
terabytes written, `_mbps` megabits per second, `_mbs` megabytes per second,
`_mt` megatransfers per second, `_mhz` megahertz, `_mm` millimetres, `_bps`
basis points (hundredths of a percent).

| Kind | Fields (`?` marks optional ones) |
|---|---|
| `currency` | `symbol`, `after?` (the symbol goes after the number), `per_thousand` (how much of it 1000 US dollars buy), `decimals?` (0 to 2), `countries?` (two-letter codes that use it) |
| `image` | `file` only (no `name`) |
| `sprite` | `image`, `x`, `y`, `width`, `height`, `anchor?` (no `name`) |
| `socket` | none |
| `memory_type` | none |
| `form_factor` | `applies_to`: `board` or `psu` |
| `chassis` | `rack_units`, `nodes?` ([see below](#chassis-with-several-nodes)), `board_form_factors`, `psu_form_factor`, `psu_bays`, `lff_bays?`, `sff_bays?`, `u2_bays?`, `expansion_slots`, `full_height_cards`, `max_card_length_mm`, `max_cooler_height_mm`, `airflow` (`low`, `high`), `fan_power_w`, `hot_swap_drives?`, `hot_swap_psus?`, `hot_swap_fans?` ([see below](#hot-swap-and-management-controllers)) |
| `motherboard` | `form_factor`, `socket`, `cpu_sockets`, `memory_type`, `dimm_slots`, `channels_per_cpu`, `max_dimm_gb`, `pcie_slots?` (`lanes`, `gen`, `needs_cpus?`), `sata_ports?`, `m2_slots?`, `u2_ports?`, `onboard_nics?` (port groups), `management?` (`dedicated`, `shared`; [see below](#hot-swap-and-management-controllers)), `power_w`, `layout?` ([see below](#motherboard-layouts)) |
| `cpu` | `socket`, `cores`, `threads`, `base_mhz`, `boost_mhz`, `idle_w`, `tdp_w`, `memory_types`, `memory_channels`, `max_sockets`, `pcie_lanes`, `pcie_gen`, `compute_score` |
| `memory` | `memory_type`, `capacity_gb`, `speed_mt`, `power_mw` |
| `drive` | `interface` (`sata`, `sas`, `nvme_u2`, `nvme_m2`), `form` (`lff`, `sff`, `m2`), `media` (`hdd`, `ssd`), `capacity_gb`, `read_mbs`, `write_mbs`, `iops`, `idle_mw`, `active_mw`, `endurance_tbw?`, `grade?` (`consumer`, `enterprise`, `performance`), `yearly_failure_bp?` (chance of dying within a year) |
| `controller` | `mode` (`hba`, `raid`), `interfaces`, `drive_ports`, `raid_levels?` (`raid0`, `raid1`, `raid5`, `raid6`, `raid10`), `pcie_lanes`, `pcie_gen`, `power_w` |
| `nic` | `ports` (a port group), `pcie_lanes`, `pcie_gen`, `low_profile`, `length_mm`, `power_w` |
| `accelerator` | `pcie_lanes`, `pcie_gen`, `slots`, `low_profile`, `length_mm`, `memory_gb`, `idle_w`, `tdp_w`, `ai_score`, `video_score`, `aux_power` |
| `psu` | `form_factor`, `watts`, `efficiency_20`, `efficiency_50`, `efficiency_100` (tenths of a percent) |
| `cooler` | `sockets`, `max_tdp_w`, `height_mm`, `passive`, `power_mw?`, `liquid?` (a cold plate), `runs_warm_mk?` (the server runs as if its air were warmer, in thousandths of a degree) |
| `server_design` | `chassis`, `board`, `parts` (each a `slot`, a `part` and a `count?`) |
| `region` | `phase_volts`, `line_volts`, `hertz`, `continuous_percent`, `hold_percent`, `diesel_cents?` (a litre; 100 if left out), `climate?` (`month_tenths`: twelve monthly means in tenths of a degree Celsius, January first; `swing_tenths`: how far the afternoon is above the mean and dawn below it; `wet_bulb_below_tenths?`: how far the wet bulb is below the air at 25 °C, 55 if left out; `month_humidity?`: twelve monthly relative humidities in percent, 45 if left out) |
| `start` | `site`, `date`, `cash`, `loan?`, `loan_limit`, `loan_rate_bps`, `free_store_units?`, `technician_cooling?` and `engineer_cooling?` (cooling waiting in the store at those cooling levels: each a `part`, a `length_m?` and a `count?`), and what it already has, described under [Starts](#starts) below |
| `site` | `width`, `height` (16 to 128 tiles), `land_price`, `tree_percent`, `roads` (rectangles), `pull_overs?` (one-tile-wide rectangles beside a road, where trucks stop), `plot` (a rectangle), `building?` |
| `flooring` | `price`, `raised`, `perforated?` (a raised floor tile that lets the air of a CRAC unit up), `build_minutes`, `sprite` |
| `wall` | `price`, `door`, `cage?` (a fence: floor closed in with one can be rented as a private cage), `containment?` (closes off an aisle without making a new room), `passes_air?` (a grille, which the air of a CRAC or CRAH gets through), `air_w_per_k?` (how much heat passes it; walls and doors have their usual figures), `build_minutes`, `sprite` (a name prefix) |
| `tray` | `price`, `carries` (`power`, `data`, `pipe`, `cold_duct`, `hot_duct`), `vent?` (a length of duct that is a vent), `mount` (`overhead`, `underfloor`), `capacity` (cables), `build_minutes`, `sprite` (a name prefix) |
| `shelving` | `price`, `store_units?` (room it adds to the store), `seats?` (researchers who sit at it: a lab desk), `bench?` (projects it lets a lab run at once: a lab bench), `monthly?` (upkeep, whole currency units), `build_minutes`, `sprite` (a name prefix). It adds store room, or is a desk or a bench, not both desk and bench |
| `research` | `field` (`hardware`, `networking`, `power`, `software`), `cost` (whole currency units, paid when work starts), `work_days` (days of work for a researcher of power 100), `requires?` (projects to be done first), `benches?` (lab benches it needs), `servers?` (test servers that must be running in the lab), `min_reputation?`. At most 64 projects in all, and none may need itself |
| `rack` | `units`, `side_slots?`, `enclosed?` (a cabinet; without it an open frame, which lets hot air round), `store_units`, `sprite` (a name prefix) |
| `switch` | `rack_units`, `ports` (port groups), `idle_w`, `max_w`, `inlets`, `inlet?` (`c14`, `c20`), `routing?` (`edge` or `core`, which makes it a router), `spanning_tree?` (`none`, `classic` or `rapid`; rapid if left out), `pairing?` (two of the model can work as a switch pair), `lines?` (for a router: the internet lines it takes; 2 for edge and 8 for core if left out), `capacity_gbps?` (switching capacity, counting traffic both ways; without it, all ports at once), `mpps?` (million packets a second; without it, 0.744 for each Gb/s of capacity), `filter_gbps?` (how much of an attack on a client behind it it filters out; a device with it and no `routing` is a firewall) |
| `net_chassis` | the case of a modular switch or router, for sale: `family` (`switch` or `router`), `rack_units` (more than `card_slots`, at most 20), `supervisor_slots` (1 or 2), `fabric_slots` and `supply_slots` (up to 8), `card_slots` (up to 16), `fan_slots` (up to 8), `fans_needed`, `idle_w` |
| `net_module` | a module for such a chassis, for sale: `role` (`supervisor`, `fabric`, `line_card`, `power_supply`, `fan_tray`), `families?` (which chassis it fits; both if left out), `idle_w?`, `max_w?`, and by role: `mpps` (supervisors: million packets a second), `capacity_gbps` (fabric: added up over those fitted), `ports` (line cards: port groups, at most 64 ports), `watts` and `inlet?` (power supplies) |
| `net_os` | a system for routers and modular devices, not for sale by itself: `runs_on` (`edge_router`, `core_router`, `core_switch`), `fee_cents?` (a month, for each device), `restart_minutes`, `forwarding_percent` (packets forwarded, against the maker's system), `pairing?` (lets a modular switch pair), `weakness_percent?` (how often holes are found in it, against 100 for the maker's system), `takeover_minutes?` (how long a router takes over from its partner; 3 if left out) |
| `pdu` | `regions`, `amps`, `poles`, `c13_outlets?`, `c19_outlets?`, `rack_units` (0 hangs in a side slot), `battery_wh?` (makes it a rack UPS) |
| `panel` | `regions`, `main_amps`, `slots` (pole spaces), `store_units` |
| `breaker` | `regions`, `amps`, `poles` |
| `power_unit` | `regions`, `role` (`transformer`, `transfer_switch`, `ups`, `battery_cabinet`, `generator`, `fuel_tank`), `store_units`, and by role: `kw?`, `battery_wh?`, `tank_litres?`, `idle_ml_per_hour?`, `full_ml_per_hour?` |
| `cooling_unit` | `regions`, `role` (`exhaust_fan`, `wall_unit`, `indoor_unit`, `crac`, `condenser`, `rooftop`, and on chilled water `chiller`, `water_chiller`, `tower`, `dry_cooler`, `pump`, `crah`, then `evaporative`, `water_tank`, `in_row`, `in_row_water`, `cdu`, `manifold`, `rear_door`, `humidifier`, `dehumidifier`), `cooling_w?` (the most heat it takes away, chills or gives off; not for exhaust fans, pumps, tanks, evaporative coolers, humidifiers, dehumidifiers or manifolds), `humidity_points?` (percent of humidity a unit can move in an hour in a room of 80 tiles; required for humidifiers and dehumidifiers, allowed for CRAC, CRAH and in-row units), `power_w?`, `exchange_w_per_k?` (exhaust fans and evaporative coolers), `circuits?` (condensers: how many indoor units), `pump_w?` (the cooling a pump can move; a chiller with this has its own pump), `connections?` (water loop units: pipe pairs), `water_ml_per_kwh?` (towers and evaporative coolers), `tank_litres?` (water tanks), `roof?` (stands on a roof only; for rooftop units, condensers, chillers, towers and dry coolers), `starter?` (given free to saves from before cooling), `store_units` |
| `cable` | `medium` (`copper`, `dac`, `multimode`, `singlemode`, `cord`, `feed`, `feeder`, `refrigerant`, `pipe`), `lengths_m` (shortest first), `price_per_m`, `reach?` (copper: `speed_mbps` and `metres`), `port?` and `speed_mbps?` (DAC), `inlet?` (cords) |
| `transceiver` | `port`, `speed_mbps`, `fiber` (`multimode`, `singlemode`, or `copper` for a module that takes a copper cable), `reach_m` |
| `provider` | none |
| `utility_plan` | `provider`, `service` (`power`, `internet`, `water`), `capacity` (kW, Mb/s or litres a minute), `m3_price_cents?` (water only: hundredths of a currency unit for 1000 litres), `handoff?` (a port group; internet only, copper gigabit if left out), `install_fee`, `trench_fee` (per tile), `monthly_fee`, `install_days`, `express_fee?`, `express_days?`, `uptime_bps`, `kwh_price_mills?` (power only; thousandths of a currency unit), `needs_transformer?` (power only: a medium voltage supply) |

A drive from a listing marked `used = true` arrives with a random amount of
wear. `endurance_tbw` sets how fast a solid state drive wears; without it the
drive is rated at 600 TB written for each terabyte it holds.

`build_minutes` is how long the builders take over one tile or tile edge, in game
minutes up to a week (10080). With 0 it is built at once.

A port group is `{ count = 2, speed_mbps = 10000, port = "sfp_plus" }`, where
`port` is `rj45`, `sfp_plus`, `sfp28`, `qsfp28`, `qsfp56` or `qsfp112`.

### Chassis with several nodes

A `chassis` with `nodes` above 1 holds that many servers, which share its power
supplies. A design describes one node and every node is built the same, so the
bays and card slots are those of one node. Each node takes its own network
cables.

### Hot-swap and management controllers

A case's `hot_swap_*` flags say which parts the technician can change while the
server runs. All are off if left out, so a server in such a case is switched off
for the work. A supply is only changed live when the server has another.

A board's `management` gives it a management controller (IPMI). With
`dedicated` the server gets one more copper gigabit port, after all its others,
that carries nothing else. With `shared` the second port of `onboard_nics` also
reaches the controller, so such a board needs two ports. Without the field there
is no controller.

In `segments.toml`, a want for dedicated servers may have `management_percent`:
how many of those shoppers insist on a server whose controller is cabled. In
`tickets.toml`, `console = true` marks work that goes through the controller:
on a whole server of the client's own it takes 60% of its `minutes` at the desk
when the controller can be reached, and goes to the technician when not.

### Motherboard layouts

A `layout` says how a board is drawn in the server builder. It changes the
picture only. Without one the game arranges the board itself. Measures are whole
millimetres on the board seen from above, with the rear on the left. A place is
the `[x, y]` of a top left corner, `x` from the rear and `y` across.

| Field | Meaning |
|---|---|
| `size` | rear to front, then across, 100 to 600 each |
| `color` | the board's color, as `#rrggbb` |
| `socket_mm` | the side of the square a processor and its cooler take up, 80 to 130 |
| `cpus` | a place for each processor socket |
| `dimms` | banks `{ at, count }` of memory slots, each 133 x 5, stacked 6.7 apart |
| `pcie?` | a place for each slot in `pcie_slots`; 15 tall and 89, 56, 39 or 25 long for 9 or more, 5 to 8, 2 to 4, or 1 lane |
| `m2?` | a place for each M.2 socket, 80 x 15 |
| `details?` | ornaments `{ kind, area = [x, y, width, height] }` |

Places are listed in slot order. With two processors, the first half of the
memory slots belong to the first. There must be exactly as many places as the
board has slots, all on the board and not overlapping. If you patch a board's
slot counts, also set a new layout or remove the old one with
`unset = ["layout"]`.

The ornament kinds are `io` (rear ports, with the board's network ports first),
`sata` and `u2` (the board's number of connectors), `heatsink`, `vrm`, `chip`,
`power`, `battery` and `header`. See
[`motherboards.toml`](../mods/base/data/motherboards.toml) for examples.

The game draws 0.6 pixels to the millimetre, and smaller for a board that does
not fit. Keep rear-to-front within 330 and across within 305 to avoid that.

### Server designs

A `server_design` is a ready-made server offered in the game. `slot` is `cpu`,
`cooler`, `memory`, `card`, `lff_bay`, `sff_bay`, `u2_bay`, `m2_slot` or `psu`.
Parts are fitted in the order listed, each into the best free slots, so list
processors first. A design that breaks a fitting rule is left out of the game,
and `--check-mods` says why.
See [`designs.toml`](../mods/base/data/designs.toml).

### Sites

A site is the map a start plays on. A rectangle is `{ x, y, width, height }` in
tiles. A tile edge is `{ x, y, axis }`. With axis `x` the line runs along x, so
`{ x = 23, y = 37, axis = "x" }` lies between tiles (23, 36) and (23, 37). With
axis `y` it runs along y, between tiles (x - 1, y) and (x, y).

A site's optional `building` has `area`, `floor`, `wall`, `door`, `rooms?`
(rectangles inside it, each walled all round), `doors?` (edges on its outline or
a room's) and `hookups?` (each a `plan` and an edge on a plain outside wall). See
[`sites.toml`](../mods/base/data/sites.toml).

### Starts

Besides money and cooling gifts, a start may say where it is and what it already
has. Everything it has is put in place free, cabled as the technician level
would cable it, and running from the first minute, at every level.

| Field | Meaning |
|---|---|
| `places?` | cities the site is in, one for each kind of mains: the one on the mains chosen is used, whatever city was picked on the map, and its prices apply |
| `delivery_percent?`, `candidate_percent?`, `leads_percent?` | how long deliveries take, how many people answer for a job each week and how many would-be clients come by, in percent of usual (10 to 1000) |
| `age_days?` | how long what it has has been running: drives have the hours, servers dust and cooling units wear |
| `trays?` | cable tray already up: each a `kind` and a run `from` one tile `to` another, along x and then along y |
| `fitted?` | equipment in place, in order: `parts` (the first the game's mains can use) or a server `design` with a `name`, `count?`; a rack or floor unit stands at `at` facing `facing` (`pos_x`, `pos_y`, `neg_x`, `neg_y`; more than one stand in a row), a panel or wall unit has `wall = true` and hangs on that side of `at`, and anything else goes in the `rack`-th rack fitted, from zero. `colo = true` rents a rack's space to clients for their own hardware |
| `pools?` | each a `name`, `system`, `servers` (the name of fitted servers) and `plans` (ready-made plans it sells) |
| `colo_plans?` | ready-made colocation plans on sale |
| `clients?` | clients already signed and in service: each a ready-made `plan` the start sells, a `segment` and a `count?` |
| `faults?` | each a `kind` (`failing_supply`, `failing_fan`, `failing_drive`, `memory_errors`, `flapping_cable` in the `index`-th server fitted, or `worn_cooling` in the `index`-th cooling unit) |

A start that cannot be set up (a server that is not online, a client with no
room) does not begin, and says why in the log.

Racks, switches, power gear, cables and modules are parts for sale, so they also
take the fields for parts above. A cable's `price` is paid per cable, plus
`price_per_m` for each metre. How the electrical and cable figures are used is in
[ELECTRICAL.md](ELECTRICAL.md). Shelving is a building material, like flooring.

### Selling

These kinds hold everything the game sells and who buys it, so a mod can add
systems, services, add-ons, kinds of client, tickets, staff and ready-made plans.
Fields ending in `_cents` are in hundredths of a currency unit. For contracts,
see [below](#contracts).

| Kind | Fields (`?` marks optional ones) |
|---|---|
| `os` | `role` (`bare_metal`, `hypervisor`, `storage`, `web`, `game`, `mail`, `cloud`, `database`), `fee_cents?` (a month, for each unit of `licence`), `licence?` (`server`, `core`, `client`, `terabyte`; `server` if left out), `licence_min?` (fewest units billed for a server), `ticket_percent?`, `memory_percent?` (memory it can sell; above 100 shares it), `software_raid?` (RAID levels it builds without a card), `install_minutes`, `memory_gb` (kept for itself), `supported?`, `weakness_percent?` (how often holes are found in it; 100 if left out) |
| `service_type` | `role` (the pools it runs on), `thread_milli` (thousandths of a processor thread that an account keeps busy at most), `memory_mb`, `base_cents` and `per_100gb_cents` (the going monthly rate) |
| `market` | `product` (`dedicated`, `vps`, `service`, `colo`), `base_cents`, and rates `core_cents?`, `memory_gb_cents?`, `nvme_100gb_cents?`, `ssd_100gb_cents?`, `hdd_100gb_cents?`, `port_100mbps_cents?`, `unit_cents?`, `watts_100_cents?`, `traffic_tb_cents?`, `commit_100mbps_cents?`, `ai_100_cents?` (each 100 points of AI score). A service takes its rate from its `service_type`. |
| `addon` | `products`, `market_cents` (what clients expect to pay a month), `cost_cents` (what it costs you for each client), `backup_percent?` (storage taken, as a share of the plan's disk), `replica?` (the copy is kept live and takes over when their server stops; needs `backup_percent`), `ticket_percent?` (100 is usual), `due_percent?` (how long their tickets may wait), `penalty_percent?` (what a late one sours), `care_days?` (a system the company looks after: days between maintenance tickets; 0 or left out for none), `firewall_mbps?` (a managed firewall: the filtering it takes on a firewall in front of the client, in Mb/s) |
| `segment` | `min_reputation?`, `firewall_percent?` (how many in a hundred require their traffic to pass a firewall), `price_percent`, `uptime_percent`, `speed_percent` (how much each matters; 100 is usual), `supported_os?`, `patience` (0 to 1000), `tickets_milli` (thousandths of a ticket for each client a month), `cpu_percent`, `memory_percent`, `disk_percent` (use at busy times), `peak_hour`, `term_weights` (monthly, quarterly, yearly), `wants`, `addons?` (each an `addon` and a `percent` chance), `names` |
| `ticket` | `products`, `cause` (`routine`, `slow`, `down`, `upgrade`, `care` for maintenance), `roles?` (keep a service ticket to the clients of these pool roles), `hands_on?`, `minutes`, `due_hours`, `weight`, `late_penalty` (satisfaction of 1000 lost for each day late), `automate_fee?` (leave out if it cannot be automated), `automate_monthly?`, `cases?` ([see below](#tickets-answered-by-hand)) |
| `rival` | `about`, `segments` (the kinds of client it goes after), `price_percent` (its price against the going rate, 20 to 300), `quality` (how content its clients are, of 1000), `outage_milli` (chance in a thousand of an outage on a day), `min_reputation?` (when it starts to compete) |
| `loan` | `about`, `amount` (whole currency units), `rate_bps` (a year's interest in hundredths of a percent), `days` (repaid over this many days, 1 to 3650), `min_level` (the reputation level that opens it) |
| `staff` | `about`, `job` (`support`, `night_support`, `technician`, `logistics`, `sales`, `researcher`), `power`, `hire_fee`, `monthly` (whole currency units) |
| `plan_template` | `product`, `service?`, `size`, `price_cents`, `setup_cents?`, `overage_tb_cents?`, `overage_mbps_cents?` (burstable), `overage_kwh_cents?`, `addons?` (each an `addon` and its `price_cents`), `upgrades?`, `sell_smaller?` (on if left out) |

A segment's `wants` are each a `product`, a `service?`, `leads_milli`
(thousandths of a shopper a month, for a middling reputation) and `sizes`. A size,
here and in a plan template, has any of `cores`, `memory_gb`, `nvme_gb` (must be on NVMe), `ssd_gb` (NVMe does too), `hdd_gb`,
`port_mbps`, `traffic_gb` (0 is unmetered, or burstable with a commit),
`commit_mbps` (burstable: the 95th percentile rate included), `units`,
`cage_racks`, `watts` and `ai_score` (the summed AI score of the accelerator cards a
whole dedicated server must carry; only dedicated servers have it).

A plan template's `upgrades` are monthly prices for going beyond its size:
`core_cents?`, `memory_gb_cents?`, `nvme_100gb_cents?`, `ssd_100gb_cents?`,
`hdd_100gb_cents?`, `traffic_tb_cents?`, `watts_100_cents?`, `commit_100mbps_cents?` and `ai_100_cents?`. What is left
out is not offered. With `sell_smaller`, a shopper who wants less than the plan
may buy it cut down for less.

A staff member's `power` is a support desk's speed in percent of the company
desk's, or for the others the percent added to the technician's speed, taken off
delivery times or added to the number of shoppers. A researcher's is the points of
work done in a day in the lab, 100 being a day of a project's `work_days`.

### The lab and research

A room with a shelving item that has `seats` and one that has `bench` is a lab.
The room with the most of them is the one that counts. Researchers work at its
desks, the best first, as many as there are seats, and every test server running
in the room (a server in a rack there that is in no pool) adds 10 percent to
their pace, up to 50. The lab runs as many projects at once as it has benches,
and splits the day's points between them. A project needs its `benches` and
`servers` in the lab each day to move. Desks and benches cost their `monthly`
upkeep by the day. Parts of any kind, and so server designs and network devices,
can name a project in `research`.

### Tickets answered by hand

A ticket's `cases` are how it can read when the player answers it. Each has
`says` (the client's message), `right` (the answer that closes it) and `wrong`
(exactly two answers that do not):

```toml
[[ticket.cases]]
says = "My server stopped answering. Even ping gets nothing."
right = "Power cycle it from the management controller"
wrong = ["Raise their bandwidth limit", "Reset their control panel password"]
```

A ticket without cases is always left to the desk.

See [`segments.toml`](../mods/base/data/segments.toml),
[`systems.toml`](../mods/base/data/systems.toml),
[`plans.toml`](../mods/base/data/plans.toml),
[`addons.toml`](../mods/base/data/addons.toml),
[`tickets.toml`](../mods/base/data/tickets.toml),
[`staff.toml`](../mods/base/data/staff.toml) and
[`market.toml`](../mods/base/data/market.toml).

### Contracts

An `sla` is an agreement about uptime, and a `contract` is a kind of job that can
be posted. Mods can add both.

An `sla` has `uptime_bp` (uptime promised, in hundredths of a percent: 9950 is
99.5%), `pay_percent` (what it does to the pay) and `credits`: steps of `over`
and `percent`. Downtime of more than `over` times what the agreement forgives
returns `percent` of the month's pay. Its `description` is shown to the player.
`min_reputation`, if given, offers it only once the company's reputation is that
high.

A `contract` has these fields. Those marked `?` may be left out.

| Fields | Meaning |
|---|---|
| `kind` | `hosting`, `storage` or `batch` |
| `role` | the kind of pool it runs on |
| `clients` | names of those who post it |
| `min_reputation?`, `weight` | who sees it, and how often it is posted compared with others |
| `standing` | reputation won or lost with it |
| `bid?` | whether the player bids for it |
| `supported_os?`, `start_days?` | needs a supported system; days to get it into service |
| `base_cents?`, `work_cents?`, `work?`, `hours?`, `memory_gb?` | batch: pay is the base plus `work_cents` for every 100 of work; `work` and `hours` are each a least and a most; free memory a server needs to take part. Work is in compute score hours. |
| `units?`, `size?`, `months?`, `slas?` | hosting and storage: least and most units, each unit's size (as for plans), terms and agreements to draw from |
| `service?` | units are accounts of this `service_type` |
| `rate_percent?` | pay, as a percentage of the going retail rate |
| `backup_required?` | whether copies in a second storage pool are a must |
| `cpu_percent?`, `memory_percent?`, `disk_percent?`, `peak_hour?`, `unit_kbps?` | how hard each unit works at its busy hour, and its traffic then |

See [`contracts.toml`](../mods/base/data/contracts.toml).

## Sprites

An `image` is a PNG file under `sprites/`. A `sprite` is a rectangle of an image
plus an `anchor`: the pixel of that rectangle that is placed on the drawing
position. For things standing on a tile, the drawing position is the top corner
of the tile's 64x32 diamond.

The base art is in [`mods/base/sprites`](../mods/base/sprites), and
[`sprites.toml`](../mods/base/data/sprites.toml) lists every rectangle.

A switch, router or firewall model can have a front of its own: sprites named
`unit_front_net_<model>_<N>u_l` and `..._r` in the model's own mod, where
`<model>` is the model's name without its mod and `<N>` the units it is drawn
tall (1, 2 or 4). Models without one show the shared switch front.

To repaint a whole sheet, copy its PNG into your mod, edit it without moving
anything, and point the base image at your file. Your mod must list `base` in
`dependencies`:

```toml
[[replace]]
target = "base:image/terrain"
value = { file = "sprites/terrain.png" }
```

To change a single sprite, add your own image and patch the sprite to use it.
This expects a `sprites/floor.png` of 64x32 pixels:

```toml
[[image]]
id = "floor"
file = "sprites/floor.png"

[[patch]]
target = "base:sprite/floor"
set = { image = "my_mod:image/floor", x = 0, y = 0, width = 64, height = 32, anchor = [32, 0] }
```

Notes:

- Pixels are drawn as they are, without smoothing. The game tints them in the
  evening; status lights and lamps stay bright.
- Equipment sprites must fit the rack outline exactly. The geometry is in
  [`rack.rs`](../crates/opendc-render/src/rack.rs). `base:sprite/led` is a white
  pixel that the game colors.
- A PNG may be up to 2048x2048 pixels, all images together up to 16.7 million
  pixels, and a sprite up to 256x256.
- Repainting does not change the content fingerprint, which saves and replays use
  to detect different game data.
- Flooring, walls and trays name their own sprites, so a mod can add new ones.
  A flooring's `sprite` is one tile. A wall's `sprite` is a prefix for four
  sprites ending in `_x_full`, `_y_full`, `_x_low` and `_y_low`. A tray's is a
  prefix for five ending in `_hub` and `_arm_0` to `_arm_3`; arm 0 points toward
  +x as the view is rotated, then +y, -x and -y.

### Racks and what is in them

- A rack's `sprite` is a prefix for four sprites ending in `_0` to `_3`: the
  front faces down right, down left, up left and up right as seen. `shelving`'s
  is a prefix for two, ending in `_x` and `_y`.
- Panels use `panel_x` and `panel_y`.
- The pieces of the power chain use `plant_<role>_0` to `_3`, one for each way
  they face. A new unit takes the picture of its role.
- Equipment in a rack is drawn with fixed names, one for the left face and one
  (`_l` or `_r`) for the right: `unit_front_<kind>_<height>` and
  `unit_rear_<kind>_<height>`.
- Cable in a tray uses `bundle_<power or data>_<overhead or underfloor>_` followed
  by `hub` or `arm_0` to `arm_3`.
- The technician uses `truck_tech_0` to `truck_tech_3`, `worker_tech_walk_0` and
  `_1`, and `worker_tech_work_0` and `_1`.

All of these are listed in
[`sprites.toml`](../mods/base/data/sprites.toml). Modded racks and shelving can
bring their own sprites; panels, equipment fronts and cable bundles can only be
repainted.

### Font and icons

Each letter is a sprite named `glyph_` plus its Unicode number in four or more
lowercase hex digits: `base:sprite/glyph_0041` is `A`. Letters are 9 pixels
tall, with capitals in the top 7 rows, and may have any width. Draw them white;
the game colors them. Add a letter the base font lacks by defining a sprite with
such a name in your own mod. Text with no glyph shows as `?`. To change a base
letter, patch or replace the base sprite.

The construction crews and the delivery truck can be repainted too. Their sprites
are `truck_`, `worker_` and `excavator_` ones (the street uses `asphalt`,
`pull_over` and `lane_line_x` and `lane_line_y`), `parcels`, `cone`, `stake`, `spoil`, `pallet`, `dust_0` to `dust_2`,
and the open trench's `dug_hub` and `dug_arm_0` to `dug_arm_3`; see
[`sprites.toml`](../mods/base/data/sprites.toml) for the full names.

Toolbar icons are the 12x12 sprites named `base:sprite/icon_...`.

The base sprites are drawn by [`tools/spritegen`](../tools/spritegen). To change
them in the game itself, edit the generator and run `cargo run -p spritegen`.

## Adding things to build and equipment

Everything in the build, store and catalog windows comes from data, so a new
entry shows up there on its own. The example
[`painted-walls`](../mods/painted-walls) is this much for each color, plus four
sprites:

```toml
[[wall]]
id = "blue"
name = "Blue block wall"
description = "A block wall, painted."
price = 70
build_minutes = 12
door = false
sprite = "painted-walls:sprite/blue"
```

Floors, cable trays, shelving, racks, switches, modular chassis and their
modules, PDUs, panels, breakers, cables, transceivers, cooling units and every server part work the same way. Fans and air
conditioners are drawn with the base game's art for their kind. How heat works is
in [the cooling values](COOLING.md). What a mod cannot do is add a
new *kind* of thing with behavior of its own, such as a machine that does
something no base equipment does. Scripts do not add behavior to equipment.

## Scripts

Scripts are [Luau](https://luau.org/), a small and safe relative of Lua. All the
`.luau` and `.lua` files under `scripts/` are run in name order, and may define:

| Function | When it is called |
|---|---|
| `on_start(game, state)` | once in each game, the first time the mod is in it |
| `on_hour(game, state)` | every game hour |
| `on_day(game, state)` | at every game midnight, after `on_hour` |

**Keep what you need in `state`.** Each call runs in a fresh interpreter, so
global variables are forgotten between calls. `state` is a table that is kept in
the save. It may hold numbers, text, true or false, and tables of those (a table
is either a list or has text keys), up to 32 KiB. A loaded game therefore
carries on exactly as the game it was saved from would have.

`game` holds facts, which a script reads but cannot change:

| Field | Meaning |
|---|---|
| `days` | whole game days since the game began |
| `year`, `month`, `day`, `hour` | the date and hour |
| `company` | the company's name |
| `cash`, `loan` | in whole currency units (US dollars, whatever currency is shown) |
| `reputation` | the company's standing |
| `clients`, `contracts` | how many there are |
| `difficulty` | `easy`, `normal`, `hard` or `sandbox` |
| `complexity` | `technician`, `engineer` or `expert`, or `mixed` where areas differ |
| `levels` | a table with a level each for `power`, `cooling`, `cabling`, `hardware` and `chores` |

A script changes the game only by asking through `opendc`:

| Call | What it does |
|---|---|
| `opendc.message(text)` | shows a message (up to 200 characters, 3 a call) |
| `opendc.add_money(units)` | pays the company, or with a negative number charges it. Shows in the books as "From mods". |
| `opendc.give_part(id, count?, length_m?)` | puts equipment, spare parts or cable in the store (`length_m` for cable only) |
| `opendc.give_server(design_id, count?)` | puts servers built to a `server_design` in the store |
| `opendc.post_job(contract_id)` | posts a job of a `contract` kind to the board, if there is room |
| `opendc.random(n)` | a whole number from 1 to `n`, the same when a game is replayed |

`count` is 1 to 100. A call may ask for at most 16 things (messages aside). They
happen after the function returns, and only if it finishes without an error.
`print` writes to the game's log. IDs are written in full, such as
`base:drive/hdd_sata_4t`.

### What a script cannot do

There are no files, network, programs or clock. `os`, `require`, `loadstring`,
`getfenv`, `setfenv`, `collectgarbage` and `math.random` are not there, and the
standard libraries cannot be changed. Only source text is loaded, never compiled
code.

One call may use 16 MiB of memory, and is stopped after a fixed amount of looping
and calling, or after one second. A script that goes over a limit, raises an
error, or asks for something impossible is turned off until a game is next begun
or loaded. The game says so and carries on. These limits keep mistakes from
harming the game. They are not a promise that a hostile script can never make it
stutter, so, as with any mod, install ones you have reason to trust.

## Language files

`lang/en.toml` maps keys to text. Later mods override earlier ones, and other
languages fall back to English.

```toml
"error.not_enough_cash" = "You cannot afford that."
"ui.window.catalog" = "Parts catalog"
```

Interface text uses keys starting with `ui.`; see
[the base file](../mods/base/lang/en.toml). `{}` marks where the game puts a
value. The parts catalog labels a data field with `ui.field.<name>` and names a
fixed choice with `ui.value.<choice>`.

The tutorial's text is under `ui.tutorial.`. It names some base parts and
buttons, so a mod that removes those may want to change it.

Entry names and descriptions are written in English inside the entries. A
language file can translate them with keys of the form
`data.<mod id>.<kind>.<entry id>.name` and `.description`, where the kind is the
list the entry is in (`cpu`, `drive`, `rack`, `place` and so on):

```toml
"data.base.rack.open_12.name" = "Châssis ouvert Gridiron 12U"
"data.base.rack.open_12.description" = "Un petit châssis ouvert pour les premières machines."
```

These keys are optional. Without one, the game shows the text the entry has,
so names of brands and models can be left alone. A mod can ship keys for its
own entries in its own `lang/` files, in English or any other language; a key
for an entry that no mod adds is reported by the checker. Only the interface
sees the translation: saves and the simulation keep the entry's own text.

`tools/dev/lang_data.py list CODE` prints what a language lacks (data texts,
then interface keys), numbered, and `lang_data.py merge CODE FILE` adds a file
of `number<TAB>text` lines. `tools/dev/check_lang.py` checks every language
file: the keys are in English or name an entry, each text has as many `{}` as
English, no key is there twice, and every `[[term]]` link names a glossary
entry. In a glossary link `[[term|words]]`, translate only the words.

### Glossary entries

The Glossary window lists every pair of keys `glossary.<term>.title` and
`glossary.<term>.body`, sorted by title, so a mod adds an entry by adding the two
keys to its `lang/` files:

```toml
"glossary.busbar.title" = "Busbar"
"glossary.busbar.body" = "A bar of copper that carries power along a row of racks. See also [[pdu|power strips]]."
```

Any text can link to an entry with `[[term]]`, which shows the entry's title,
or `[[term|words]]`. Links are drawn in a link color; in Why? panels and in the
glossary they can be clicked. A link to a term that has no entry shows as plain
words.

## Blueprints

Each `.toml` file in `blueprints/` is a blueprint of racks, or of a whole area
with its floor, walls, trays, shelving, panels and backup power, that appears in the
player's library while the mod is on. Players can place and copy it but not
change it. The easy way to make one is to save it in the game, press
**Export...** and put the file in your mod. Its `name` and `tags` are shown as
written. IDs in it are full ones, such as `base:rack/open_42`, so it can use
parts from any mod. `--check-mods` reads every blueprint and fails if one cannot
be read or names a part that no mod in play has. A file of racks says
`format = 1` and one of an area `format = 2`, which builds older than areas
refuse. A file may be up to 4 MB. Blueprints do not change the
content fingerprint, so adding or editing one never affects a saved game.

A blueprint made for one kind of mains should say so in its name: on the other,
the game offers stand-ins for the parts that do not suit.

## Music

OGG Vorbis files in `music/` join the jukebox while the mod is on, named after
their files. Those in `music/jazz/`, `music/ambient/`, `music/funk/`,
`music/celtic/`, `music/classical/`, `music/reggae/`, `music/pop/`,
`music/rock/`, `music/techno/` or `music/synthwave/` are of that kind; the rest are listed as **Added**. Music is read from folder mods only,
not from zips. A file may be up to 64 MiB. Nothing needs to be declared in
`data/`. Include only music that you have the right to share, and name its
author and license in the mod.

## Saves

A save records a fingerprint of the game data it was made with, the mods that
were on, and what their scripts keep in `state`. When the data or the mods differ
from those now in play, the save still opens as long
as every ID the game in it uses is still there, and the player is told what
differs. Repainting sprites changes nothing.

So that players keep their games when your mod changes:

- Adding entries and adjusting numbers such as prices is safe.
- Do not remove or rename an entry a game may be using.
- Do not take ports, slots, bays or outlets away from existing hardware. The
  game does not check for this, and a loaded game that uses them may not behave.
  Make a new entry with its own ID.

## Limits

Mods are treated as untrusted. Only `mod.toml`, `.toml` files under `data/`,
`lang/` and `blueprints/`, `.png` files under `sprites/` and `.luau` or `.lua` files under
`scripts/` are read, and `.ogg` files under `music/` of a folder mod when they
are played. One mod may have at most 4096 files and folders,
4 MiB per file read and 32 MiB read in total. Folder mods may not contain
symbolic links. Zip files with paths that point outside the mod are rejected.
