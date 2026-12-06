# Roadmap

Each milestone ends with passing CI on all three platforms, headless screenshots
and a downloadable build to play-test.

## M0: Foundations

- [x] Rust workspace, licenses, README
- [x] Isometric view with pan, zoom, rotation and tile picking
- [x] Headless screenshots
- [x] Three-platform CI with downloadable builds
- [x] A browser demo on GitHub Pages, published from `main` by CI
- [ ] Play-test of the window on macOS and Windows
- [x] Updating from inside the game, from testing or stable releases

Versions: 0.1.1 adds typed plan prices, the inventory window, placement
previews and moving equipment, as test builds. 0.2.0 is the finished M1,
released as stable on 2026-11-28. 0.2.1 came out as test builds only. 0.3.0 is
the finished M2 and 0.4.0 the finished M3, both released as stable on
2026-11-30. 0.10.1, the first part of M9 and everything since 0.4.0 (M4 to M8),
went out as stable on 2026-12-04 by the owner's choice, although patch versions
are normally test builds only. 1.0.0 (M9 finished and every gap left from M4 to
M8) is in test builds from 2026-12-06; the owner decides when it goes out as
stable.

## M1: Playable vertical slice

All of it is built and was released as 0.2.0 on 2026-11-28.

1. [x] Simulation core (commands, tick, hashing, replay tests), mod loader, base data
2. [x] Renderer and sprite generator: generated PNG art that mods can repaint,
       walls with cutaway, racks with live contents, day and night
3. [x] Interface: windows, toolbar, status bar, tooltips, date and speed controls,
       with a parts catalog, settings and mods report
4. [x] Campus construction: land, flooring, walls, doors, utility and network entry
       points, cable trays. One floor level; the data model leaves room for more.
       Building takes game time, with animated construction crews.
5. [x] Server builder with compatibility rules that explain each rejection, and
       saved designs. Servers are ordered, delivered by truck and held in storage.
6. [x] Racks and cabling: front and rear views, panel, breakers, PDUs, overload
       trips (both power regions), switches, Cat6, DAC and fiber, tray routing
7. Economy, in two builds:
   - 7a. [x] OS roles, server pools, retail sales (dedicated servers, VPS,
     colocation and cages, services), plans and price books, clients and support
     tickets, metered network traffic, daily money with a measured power bill,
     reputation unlocks
   - 7b. [x] Job board and repeat clients, batch, burst, hosting and storage
     contracts, SLAs
   - Done early, after play-testing 7a: [x] RAID, hot spares and drive failures,
     burstable traffic, hiring staff, answering tickets by hand, dense chassis,
     a monitor window
8. [x] Saves (save slots, autosave, quicksave), settings (complexity,
       difficulty and sandbox, currency and units), designs shared between
       saves, mod manager, first script hooks, example mods, `MODDING.md`
9. [x] "Why?" views and a Problems window for unpowered, unlinked, slowed or
       loss-making equipment, and a short tutorial

The browser demo stays at M1, to stay light (decided 2026-11-28): it is built
from the 0.2.0 release and no longer from `main`. Since 2026-11-29 CI no longer
builds or lints the newer code for the browser at all.

## 0.2.1

Asked for after playing 0.2.0, built in this order:

1. [x] The mod that parts and buildables come from, shown with them
2. [x] Racks that can be renamed
3. [x] Managed support that differs from unmanaged
4. [x] NVMe, SSD, hard disk and mixed storage for virtual and dedicated servers
5. [x] Game server, email and cloud services, each with its own software
6. [x] More 2.5" hard disks, 2.5" storage cases and storage boards
7. [x] Monitor graphs for power and internet, and an uptime (SLA) panel
8. [x] More than one RAID array in a server, and drives set aside for backups
9. [ ] Hot-swap bays, management controllers (IPMI), consumer and server cases
       (bays and controllers are part of 0.4.0; the tower cases wait)
10. [x] More providers, and cable faults, to make redundancy matter (built as
    part of M2)

## 0.3.0 (M2)

Released as stable on 2026-11-30. It was built as test builds, one after each
stage:

1. [x] The power chain: transformers, transfer switches, floor and rack UPS,
       generators, fuel and deliveries, several panels (A and B sides), outages
       of power and internet lines, and more providers
2. [x] Upkeep by your technician or by service contract, with failures when it
       is skipped and test runs that find them early; cable faults; manual phase
       balancing at Expert; the 99.99% agreement; moving utility boxes
3. [x] Sound effects (8-bit) and music (16-bit style): 100 tracks of ten
       kinds, a jukebox, and music of your own (moved ahead of blueprints)
4. [x] More hardware and business content, a used market, and search, filters
       and sorting (asked for before blueprints)
5. [x] Drive wear, drive health and changing drives before they fail (asked for
       before blueprints)
6. [x] Bulk cabling: connect, unplug and replace many cables at once, with old
       cables left in until the new ones can take over
7. [x] Planning mode
8. [x] Rack blueprints, with their own window
9. [x] Copying, pasting and moving areas

## 0.4.0 (M3): cooling

Released as stable on 2026-11-30. It was built as test builds, one after each
stage. The answers behind it are in
[the design notes](DESIGN.md#m3-cooling-040).

1. [x] An air temperature on every tile with a map overlay, what too much heat
       does, a level for each area of the game, fans, split and CRAC units,
       aisles, blanking panels, containment, a raised floor and room
       temperatures. PUE
2. [x] Hot-swap bays, power supplies and fans, and management controllers
       (0.2.1, item 9, without the tower cases)
3. [x] Chilled water with pipes, cooling towers and a water supply, free
       cooling and heat waves
4. [x] Cooling in the row and on rack doors, liquid cooling, and humidity
5. [x] Checks and servicing for cooling equipment and tanks, wear, breakdowns
       and leaks, and spare units that stand by
6. [x] A room unit cools its whole room; ducts and vents; enclosed racks
7. [x] Selling what is in the inventory

## 0.4.1

Small additions, as test builds.

1. [x] The temperature beside the pointer on the heat map, hourly Monitor graphs
       with PUE, wall fans that leave humidity alone, and weather in the bottom
       bar

## Later milestones

- **M4 (0.5.0):** Networking and software depth, in stages: routers, switching
  capacity and modular core equipment; link aggregation, redundant uplinks, loops
  and spanning tree; VLANs and trunks; firewalls, addresses, attacks and
  vulnerabilities; replication; RAID build status and more hardware faults.
  All five stages are built: network equipment; redundancy and traffic
  (spanning tree, loops, link aggregation, pairs, several internet lines,
  nightly backups); VLANs and trunks; security (firewalls with rule lists per
  VLAN and service, managed firewalls, attacks with filtering and null routing,
  holes in network gear and server systems, break-ins, abuse, address blocks and
  DHCP at Expert); and replication, RAID rebuilds and more hardware faults. See
  [the design notes](DESIGN.md#m4-networking-050).
- **M5 (0.6.0):** Career: research tree (hardware, networking, software and new
  kinds of client, with a researchers' log), reputation tiers, much more
  hardware with GPUs and AI contracts, market rivals, loans, advertising and
  lobby tours, difficulty settings. The balance pass came with 1.0.
- **M6 (0.7.0):** Staff and operations: technicians, shifts, skills, tickets
  (pinned to people or teams), spares, shipping lead times that vary, and
  maintenance plans.
- **M7 (0.8.0):** Quality of life: graphics, audio and keybind
  menus, rooms with names and types, decorations, cable colors, notepad, client
  approval, undo, search and more. See [the design notes](DESIGN.md#m7-quality-of-life-080).
- **M8 (0.9.0):** Globalization: a world map with about 120 places, several sites
  under one company, regional prices, climate and power standards, clients with a
  home and redundancy contracts, WAN links, natural disasters with insurance and
  safeguards, a company window. The build window gained pages. See
  [the design notes](DESIGN.md#m8-globalization-090).
- **M9 (0.10.0):** Polish before release, part one: Settings in tabs
  (General, Customization, Graphics, Locale, Accessibility, Sound, Saving,
  Keybinds, Updates), a main menu, and a pause menu.
  See [the design notes](DESIGN.md#m9-polish-0100-part-one).
- **1.0 (1.0.0):** Polish and every gap left open: the Business window split in
  four, a tidier toolbar, keys with Ctrl, Shift and Alt, credits, a glossary,
  a feedback window, a better tutorial, a New Game with company name, seed and
  four more starts, tower cases, translated game data, a balance pass, smaller
  and faster builds, and a crash log. See
  [the design notes](DESIGN.md#10-polish-100).
- **Mod repositories (idea):** players add repositories of mods and browse and
  install from them in the game, like a workshop anyone can host. See
  [the design notes](DESIGN.md#mod-repositories-idea-not-built).
- **After 1.0:** more music, signed packages, human translations; then
  historical and future eras, multiplayer and a mod browser.
- **Ideas for after 1.0, most likely:** several regions with different
  countries, each able to have its own power standard, for redundancy between
  sites and for different clients.
