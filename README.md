# OpenDC

An open source data center building game with low-pixel isometric art, written in
Rust for Linux (x86-64), macOS (Apple Silicon) and Windows (x86-64).

Design servers part by part, build a campus, rack and cable your hardware, keep
it powered and cooled, sell hosting and take on client contracts. The whole game
is meant to be moddable.

> **Version 1.0.** Build a campus, design servers part by part, rack, power,
> cool and cable your equipment, run your own network, and sell dedicated and
> virtual servers, services and colocation to clients. Deal with failures,
> break-ins and support tickets, hire and train staff, research new technology,
> borrow from the bank and compete with rivals, on as many sites around the world
> as you like. There is no goal and no game over: play as long as you like.
> Three difficulties and three levels of complexity, a tutorial and a glossary,
> mods, and twelve languages (all but English machine translated). Prices and
> the difficulties were set by a balance pass played by scripted companies. See the
> [roadmap](docs/ROADMAP.md) and [design](docs/DESIGN.md).

OpenDC is not affiliated with [atlarge-research/opendc](https://github.com/atlarge-research/opendc),
a datacenter research simulator with the same name. It is also not affiliated with
the game *Dead Sector*, which is one of its inspirations.

**Website:** <https://antisyntax0.github.io/OpenDC/>

## Play in your browser

**[Play the demo](https://antisyntax0.github.io/OpenDC/demo/)**, with nothing to
download or install. It stays at the first milestone, version 0.2.0, to stay
light; later milestones are in the download only. In the demo
**nothing is saved** (closing or reloading the page ends your game) and only the
base game's content is in it. It needs a computer with a mouse and keyboard, and
a browser with WebGL 2. Some workplaces and remote desktops block the site or
turn graphics acceleration off.

## Building

When the game opens, name your company and its first site (or keep the names
suggested, or roll others) and pick how to begin: a small room with savings,
empty land with a large loan, a cold-climate site far north where outside air
cools for free but deliveries are slow and few people apply for jobs, a cramped
city rooftop with expensive power and customers nearby, a bought-out rival with
worn servers already running, clients who came with it and faults on their way,
or a colocation building already split into suites with tenants in them. The
**seed** shown there decides the game's luck; the same seed, start and choices
give the same game again. The game starts paused; you can build while paused.
There you also choose a difficulty (Easy, Normal, Hard or Sandbox), which sets
the market, the price of parts and how often things go wrong, and a complexity
(Technician, Engineer or Expert), which sets how much you do by hand. You can set
it apart for each part of the game. It can be changed later in Settings, as can
the currency and whether lengths are metric or imperial.
**Play the tutorial** on that screen leads you from an empty room to your first
sale, in the back room. `F1` shows or hides it, and its text names the keys as
you have bound them.

- **Build** (`G`): choose land, flooring, a wall, a door, a cable tray or shelving, then
  click or drag on the map. The cost, or the reason it cannot be done, shows
  before you let go. Floors and land fill a rectangle. Walls follow a straight
  drag or outline a rectangle, and a single click takes the nearest tile edge.
  Trays follow an L-shaped path. On a tall wall, point at its base.
  The "Other" page holds furniture and shelving: they start along x, `R` turns
  them, and a drag lays a row the way they are turned.
- **Remove** (`X`): the same tools take things away and refund what you paid.
  Things that came with your start were free, so removing them returns nothing.
- **Utilities** (`U`): compare providers, choose a plan, then click a plain
  outside wall where the line should come in. A trench is dug to the road.
  Installation takes game days, and express costs more where it is offered. The
  Connections tab changes plans, cancels orders, disconnects and moves a box to
  another wall (a line in service gets a new trench and is out for a day).
  Click a box in the world to open its connection there.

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
- **Parts:** racks, rack shelves, switches, power gear, panels, breakers, cables
  and modules.
- **Names:** click the name field in the builder to call a design what you like.
  Pools and plans can be renamed too.
- **Dense cases** hold two, four or eight servers that share power supplies. You
  design one, and every node is built the same. Each node needs its own network
  cable.
- **Tower cases** are cheap desktop and workstation cases (the ready-made *Tower
  server* and *Workstation tower* use them). They go in a rack only lying on a
  **rack shelf**, which you buy under Parts and keep in the store: the technician
  fits one under each tower and it comes back to the store with the tower. Its
  unit counts in the tower's height. The rack window says when a tower has no
  shelf to stand on; a workstation needs the heavy-duty shelf.
- **Orders:** designs cost nothing; ordering one pays for its parts. A truck
  brings the goods after hours or days, depending on the slowest part, and they
  wait in the store. You can cancel until they arrive.
- **Inventory** (`J`): equipment, cables and spare parts in the store, what is
  on the way, and how much room is left. **Sell** what you no longer want: a
  buyer collects it by truck a day or two later and pays then, 75% of what the
  shop asks today. Worn drives and equipment fetch less, and broken things only
  scrap value. Cable cannot be sold.

### Racks, power and cables

1. **Make room.** The store is small. Add shelving from the Build window.
2. **Run trays** for power and data from where the lines come in to where the
   racks will stand. Cables between racks only go along trays.
3. **Order** what you need in Servers: a rack, a wall panel, breakers, power
   strips (PDUs), a router, a switch and servers.
4. **Place** a rack on the floor and the panel on a wall: open the
   **Inventory** (`J`), pick it and press **Place**. A see-through copy follows
   the pointer, green where it can go and red where it cannot, and an arrow
   shows which way a rack's front faces. Press `R` to turn it. Then click a rack
   in the map to open it, and click a unit to mount equipment.
5. **Power:** open the panel (`P`, or click it) to give each strip a breaker.
   Then, on a rack's rear, plug each server and switch into an outlet.
6. **Network:** on the rear, click a port, then a port that lights up, and pick
   a cable. Link servers to a switch, the switch to a router, and the router to
   the internet. Buttons repeat a job across the rack.

**Routers** *(new in 0.5.0 test builds)*: a new server or switch gets online
only through a router that sits on the internet line, with switches behind it.
There are small fixed edge routers, and modular core routers. Every
switch and router has a **switching capacity**, counted both ways, and traffic
through one that is asked for more is slow. Most switches keep up with all their
ports; some budget and used ones do not. The Network level adds packets a second
at Expert. There are eleven routers, from a small gigabit edge router to
core routers with 25 and 100 gigabit ports.

**VLANs** *(new in 0.5.0 test builds)*: at the Engineer and Expert Network
levels, colocation and dedicated clients must each sit in a VLAN of their own.
Pick a cable in the rack window to tag a switch port with a VLAN, make, name and
delete VLANs, and give a client their VLAN on the Clients tab. A machine in the
wrong VLAN is off the network, and two clients in one VLAN see each other's
traffic and are upset. Server controllers and switch administration use the
management VLAN. At Expert you can limit what a trunk between switches carries.
At Technician it is all done for you. Raising the level gives your existing
clients VLANs of their own, and nothing goes off.

**Security** *(new in 0.5.0 test builds, rules in 1.0)*: attacks flood one of
your clients, more often and harder as your reputation grows. Routers and
firewalls on a client's way filter some of it. At the Engineer and Expert Network
levels you can pay a daily fee to have attacks on a client filtered, as long as
the filtering on their way is as big as the flood, or cut their address off the
internet for the attack, which spares everyone else. Without either, the client
is off and every client is slowed. Routers and firewalls keep an ordered **rule
list** (the Firewall Rules window): each rule allows or denies a VLAN and a
service (web, mail, game, SSH, database), and the first that fits counts. A
rule that denies what a client buys cuts them off, and Why? names the rule. A
list that ends by denying everything else is on its guard, which keeps out
break-ins and abuse; one that does not lets them through. Until you change it, a
device follows an automatic list made from what your clients buy. Holes are
found in the software of switches and routers and in the systems your servers
run: patch them within a week, which restarts the device or server, or have a
guarded router or firewall in front. Intruders also try servers and switches
directly. A client's machines may send abuse, which a guarded router or firewall
blocks; otherwise it costs standing until they are cut off. Some clients, such as
clinics and enterprise teams, require a firewall in front of their machines and
are upset without one, and plans can sell a **managed firewall**, which takes
filtering on a firewall in front of the client. VLANs can be given blocks of
addresses, and a machine beyond the addresses of its VLAN is off. At Expert a
block has a DHCP pool, single machines can be given static addresses, and a
pool that runs out or two machines on one address are problems. At Technician
all of this is handled for you, except that attacks that outgrow your filtering
still take the client off.

**Globalization** *(new in 0.9.0 test builds)*: the globe button opens a flat
**world map**. Click a continent, then a state or country, then a city, to see
what land there costs, its mains, climate, taxes, wages and the disasters it is
prone to, and buy a plot: a new site with its own equipment, staff, store and
clients, all run every minute under one company. The **Company** window shows a
card for each site (income, power, PUE, uptime, clients, staff), a news feed of
all of them, insurance and safeguards against hurricanes, tornadoes, blizzards,
floods, wildfires, quakes, tsunamis, grid blackouts and extreme weather, **links**
between distant sites so clients on redundancy contracts (who pay 35% more)
carry on when one fails, and transfers of staff and spare parts. Clients have a
home and mind a long way to you. New games can start in any city. Prices, tax,
wages, mains and climate follow the place; money also shows in the local
currency. The Build window now has pages for land, floors, walls, doors, trays
and shelves.

**Languages** *(new in 0.10.0 test builds)*: the interface can be shown in
English, French, Italian, German, European and Latin American Spanish,
Portuguese, Polish, Russian, Simplified Chinese, Japanese and Korean (Settings,
Locale tab; the computer's language is used until you pick one). The
translations are machine-made first drafts that no native speaker has reviewed
yet, so wording may be off, and the picker marks them "machine translated";
fixes are welcome in `mods/base/lang`. From 1.0.0 the names and descriptions of
parts, places, clients and the rest are translated too, except brand and model
names. Letters the
game's own font lacks are drawn with open pixel fonts, credited in
[docs/FONTS.md](docs/FONTS.md).

**Interface and help** *(new in 1.0.0 test builds)*: the business window is
split in four: **Business** (overview, pools, plans, clients, tickets and
contracts), **Staff**, **Finance** (the bank, ads and rivals) and **Research**,
each with its own toolbar button and key. The toolbar gains **Power** and
**Messages** buttons and loses New Game, Saves and Mods, which are on the menus.
A searchable **Glossary** (`Shift`+`F1`, or the book on the toolbar) explains about
40 words of the trade, from PUE and RAID to spanning tree and null routes;
highlighted words in tooltips and Why? panels lead to it. The main menu shows
the version and has **Mods** and **Credits** (the game, music, fonts, map data,
libraries and licenses). Keybinds take `Ctrl`, `Shift` and `Alt`. **Feedback**
(main menu, pause menu or `Ctrl`+`K`) turns a bug report or an idea into a new
GitHub issue that opens in your browser, filled in with the version, your system
and a short summary of the game; you send it from your own GitHub account.

**Polish, part one** *(new in 0.10.0 test builds)*: the game opens to a **main
menu** (Continue Game, New Game, Load Game, Settings, Exit to Desktop) over a
picture. `Esc`, with every window closed, opens a **pause menu** over the
blurred game (Resume, Save, Load, Exit to Main Menu, Exit to Desktop), and the
music goes quiet and muffled, as if behind a door. **Settings** is now the
first button of the toolbar and has tabs: General, Customization, Graphics,
Locale, Accessibility, Sound, Saving, Keybinds and Updates. The Settings
section below says what each holds.

**Quality of life** *(new in 0.8.0 test builds)*: the **Customization** tab of
Settings names your company and data center and colors walls, floors, trays
and each kind of cable. Click a room's floor to open the **Room** window and name
it; the name shows on the floor. Utility boxes can be named too. A **Notepad**
keeps several notes for each save, and a Global set for all games. Under
Settings, the **Graphics** and **Saving** tabs set a frame rate limit, vsync, a frame
counter, window mode and size, day-night strength, and how often the game
autosaves and how many autosaves it keeps. The **Keybinds** tab rebinds every keyboard action. The music mutes when the window loses
focus. In the Business window you can choose to approve clients by hand, all
automatically (the default), or by type of service and price.
Also: **undo and redo** (Ctrl+Z or F6, Ctrl+Y or F8; up to 100 steps), a **Go to** palette
(Ctrl+K), a **Messages** log, per-category music mixer, alert settings that pause
or slow the game, color-blind and high-contrast filters, rack color tags, a cost
preview with warnings, **photo mode** and a tray layer toggle, a paint strip to
color one lit cable, and 11 furnishings (desks, vending machines, toilets and
more) whose comfort helps staff rest in lounges, break rooms, restrooms and
offices. A full rack now shows seams every nine units.

**Staff and operations** *(new in 0.7.0 test builds)*: every technician you hire is
a worker of their own, and several work at once on different jobs from the one
queue. Each person has a shift (day, evening or night) and only works then,
unless you put them **on call**: they work any hour at one and a half times the
pay, and they tire. A tired person works up to 30 percent slower, and someone
worn out for two weeks, or unpaid for three days, quits. People have four
trades (hardware, network, power, support), each from level 1 to 5, and learn
from the work they do; a course costs a month's wage for each level and takes
five days. Harder jobs (upkeep, changing a cable, changing modules) need a
level 2 or 3. The **Staff** window lists a fresh set of candidates each week (a
recruiter makes it eight instead of three), some of them better and more expensive. At
the Engineer level of chores and above, the inventory has **Rush delivery**
(half the wait for half as much again) and a **Keep at least** control on each
spare part that orders more by itself. Your own technician still comes by truck.
Delivery times vary by chance from day to day, from 80 to 140 percent of what
suppliers quote. On the **Tickets** tab each kind of ticket can be **pinned** to a person
or a team (everyone on one shift): it waits up to an hour for them before
anyone else takes it. Support staff learn from the tickets they answer, and
each level makes their desk a quarter quicker and their clients happier.
**Maintenance Plans** (a window of its own, opened from the Staff tab or Ctrl+K)
hold rules from the Engineer level of chores: service or check a kind of
equipment, or everything in a room, so many days apart, in a shift and by a
person, a team or anyone, with what is next due, what is overdue and the cost a
month. Equipment no plan covers keeps its own schedule, and one button makes
plans out of those schedules. At the Technician level upkeep stays automatic.

**Research** *(new in 0.6.0 test builds)*: build a lab. Lab desks and lab benches
in one room make it a lab (they are in the build menu, with shelving), and hired
researchers sit at the desks and work on the projects of the **Research**
window. A project costs money to start and days of work, and
each bench lets the lab run one at a time. The research list opens the fastest
networking (25, 100 and 400 gigabit) and the cards and racks for dense,
GPU-heavy servers; suppliers will not sell what it opens until it is done.
Software projects open systems for pools (a hardened server and hypervisor
system, a container platform sold as container hosting, and an AI software
stack), and client projects bring stricter kinds of client who pay more:
hospitals, banks and insurers, public bodies and AI research labs, who insist
on those systems, on backups or live replication, and mind outages and
slowness more. The **Researchers' log** button shows who worked on what, and
when, and who finished it. The **Eight-card training server** design and AI
training and inference jobs on the board come with the GPU projects.
Servers running in the lab room that serve no clients make the work go faster.
Desks and benches cost upkeep every day.

**Lobby** *(new in 0.6.0 test builds)*: furnish a room with a lobby desk, plants
and sofas (all in the build menu) and mark it on the **Ads** tab of Finance with "Mark a
room as the lobby", then click a tile of the room. The tab shows the tour score
out of 100 and how many points more likely big clients touring the site are to
sign. Tidiness counts too: dusty servers, failed cables left in, equipment
behind with its upkeep, an overflowing store and lobby furniture still being
built bring it down, and an untidy site counts the amenities for as little as
half. The room is tinted on the map while the tab is open.

**Rivals, loans, ads and sales** *(new in 0.6.0 test builds)*: four rival companies
compete for your clients at renewal and make news with price cuts, outages and
launches; clients who leave can be won back with a discount. The bank lends more
and cheaper as your reputation level rises, and a missed payment costs you. Pay
for advertising by kind of client. Now and then one kind of part goes on sale
for a few days.

**Servers that wear** *(new in 0.5.0 test builds)*: dust builds up inside servers
and makes them run warmer until the technician cleans it out. Memory and
processors can start to give errors: a server with bad memory crashes now and
then, one with a bad processor crashes less and runs slow, and a power supply that
sags trips its server now and then. All stay that way until the part is changed. A management controller tells you at once;
without one it is found when the server crashes or on the morning round. A drive
that would have died suddenly sometimes warns first, more often at the
Technician level and never at Expert. While an array rebuilds, you see how far
it has got, clients on that server are slow, and the other drives in it are
three times as likely to fail.

**AI clients** *(new in 0.6.0 test builds)*: AI start-ups and AI training
labs rent whole servers with accelerator cards. A dedicated plan has an AI score,
the summed score of the cards the server must carry, and only a server whose cards
give that much, as cooled and linked, can be sold. Training labs also want a
25 GbE port and a great deal of storage, and are upset by slowness, so the cards'
heat has to be dealt with.

**Live replication** *(new in 0.5.0 test builds)*: the replication add-on keeps
a live copy of a client's disk on a second server, which the plan has to have room
for. If the client's own server stops, the copy takes over after ten minutes, and
the copy's stream loads the network between the two servers.

**Modular core switches and routers** *(new in 0.5.0 test builds)*: press
**Network builder** in the Servers window. Pick a chassis, then fill it with
supervisors, fabric modules, line cards, power supplies and fan trays. The
builder tells you what is missing or does not fit, and what you have no spare
of. Save designs and order them. In the rack window, **Modules and system**
changes what is in one that is mounted: cards, power supplies and fan trays go in
while it runs, and so do supervisors and fabric modules with a spare in place.
Changing the only one for another makes the device restart. Routers and modular
devices can run their maker's system or one of several others, which differ in
monthly fee, restart time and how many packets they forward.

**Spare cables** *(new in 0.5.0 test builds)* behave by the Network level:

- **Technician:** matching cables between the same two devices work as one, and
  any spare takes over at once.
- **Engineer:** spanning tree lets one way carry traffic and holds the rest as
  spares. Switches with the classic kind take about a minute over a spare. A ring
  through a switch with **no spanning tree** (some budget and used ones) is a
  **loop**, which takes down every switch joined to it until you break it.
- **Expert:** group two to eight matching cables from a cable's panel in the rack
  window, turn a switch's spanning tree off or on, and choose the root switch. A
  ring through a switch with spanning tree off is a loop too.

At the Expert level, two switches of a model that allows it can be **paired**
from the rack window, and a group of cables can then go one to each of them, so
either can fail or restart while the other carries on. A second router must be
paired with the first, and the system it runs sets how long it takes to take
over; below Expert a spare router takes over by itself. A router takes several
internet lines (two for an edge router, more for a core one) and shares its
traffic over them. At Expert, each night's **backup jobs** copy changed data from
the servers that run clients to the servers that keep their backups. Each is one
connection, so it goes at the speed of one port and not of a whole group, and a
long one can slow clients on the same cables. The Business window sets when they
start.

The **Why?** window of a server or switch lists the cables, devices and provider
it has **no backup** for. A server with cables to two switches uses one and keeps
the other in reserve. In a game saved before this, what you own or have ordered
keeps its spare cables and loops as they were until you press **Use new rules for
all**.

In a game saved before routers, everything you own or have on order **works as
before**, with no router and no capacity limit, even after you move or cable it
again. It also works behind a router. What you buy afterwards needs one. Once a
router is on each line, **Use new rules for all**, in the rack window of any
older equipment, brings the whole site under one set of rules. A sandbox can
turn the need for routers off.

**Bulk cabling:** press **Cable this rack** in the rack window, or hold `Ctrl`
(`Cmd` on a Mac) and click or drag a box over equipment there, or over racks on
the map. The window also has a list with search, filters and select all. On
**Connect**, choose power, network or both, and any switches and strips you
prefer. The preview puts two power supplies on two sides, where you have two
panels, and shares the load; change or leave out any line before you run it.
**Redo** plans cables that are already there again. **Unplug** and **Replace**
work on many cables at once. With Redo or a change of cable kind, each old cable
stays in until the technician changes over to the new one, one at a time. A
server with two supplies stays up while its cords move; one with a single supply
or network cable drops it for a couple of minutes, or somewhat longer where
cables trade ports. Call off a waiting cable in **Unplug**. At the Expert level
nothing is suggested: you choose each outlet, port, panel place and phase.

A technician drives out and works through your jobs one at a time. Orders can be
queued while paused. Watch the loads: an overloaded breaker trips after a while
and stays off until you reset it. A load test shows what a rack draws when busy.
Click a tray to light up the cables in it, and use **Choose way** when a cable
should take a particular route. See [the electrical notes](docs/ELECTRICAL.md);
the values are a game's, not an installation guide.

**Planning:** press the pencil on the toolbar, or `Z`, to draw up changes
without making them. The clock pauses (you may start it again), and what you
build, place, cable, move or take out goes into a named plan, checked against
the site as built plus that plan. You can plan racks, equipment, cables,
construction, land, backup power and utility lines, even things you cannot yet
afford or have not unlocked, and on land you do not own. Loans, fuel, upkeep and
spare cables or drives cannot be planned. Without entering the mode, hold
`Shift` while you place or click to plan that one thing. The plan window shows
what stands in the way, what would be ordered and what it costs. **Carry out**
all of it, or pick rows (`Ctrl` or `Cmd` picks more) and carry out those with
what they need. Choose to install equipment as it arrives, or all at once when
everything is there. If you cannot pay for what you chose, nothing happens;
locked changes stay planned. Outside planning mode, planned things show faintly
on the map and in racks (planned cables are not drawn), with a label that opens
each plan; the plan window can hide them. Only the plan you are editing counts
while you edit, so two plans can be alternatives for the same space. To see one:

```sh
opendc --start base:start/starter_room --commands docs/examples/racks.toml \
    --commands docs/examples/plan.toml
```

**Blueprints:** the blueprint button on the toolbar opens your library. A
blueprint holds one rack, or several with the cables between them: equipment,
cabling, pools, drive arrays and space for rent, and at the expert network level
cable groups, spanning tree settings and roots, pairs and the backup hour. **Save from the site** picks
racks on the map (click them, or drag a box over a row), and **Blueprint** in the
rack window saves that one. The library has search, tags, filters and sorting,
and shows a picture of each blueprint, its parts, what is in the store, its
price and its power draw. You can rename, duplicate and delete your own, and
**Edit list** swaps or removes equipment and changes pools. **Workbench** opens a
blank room where everything is free, unlocked and instant, to redraw one or start
from nothing with the ordinary tools.

To build one, press **Place** and click free floor (`R` turns it), or click an
empty rack to fill it. Before you confirm, the game shows the cost and what it
would order, suggests where the cables that leave the racks should go and which
pools to use, and marks parts you cannot get (locked, from a mod you do not have,
or made for other mains) with a stand-in you can accept. Anything left out is
listed. Build it as the parts arrive, all at once, or only add it as a plan. In
planning mode it joins the plan you are editing. Blueprints are in every saved
game, one file each in the `blueprints` folder inside the saves folder:
**Export** and **Import** share them, and mods can include them. A few ready-made
racks for both mains come with the game.

**Areas:** **Select an area** in the blueprint window and drag a box over part of
the site (`Ctrl` or `Cmd` and a drag adds a box or takes one away), then tick
what to take: floor, walls, trays, shelving, racks, cables, panels, backup power.
How the network is set up (cable groups, spanning tree, pairs and the backup
hour) goes with the racks and cables.
**Copy** places it again, turned, mirrored or several in a row, and **Save to
library** keeps it as a blueprint. **Move** takes the equipment itself somewhere
else. The new place is built first, then your technician moves one rack, panel or
unit at a time, in an order you can change, so that only part is down at once.
You choose where the cables that lead out of the area go, when it starts, and
whether the old structure is removed. Told at least three days ahead, clients
mind the downtime less (and those with their own equipment there must be told).
Nobody pays for time they were down.

**Backup power:** utility lines fail now and then. A rack UPS (a power strip
with a battery) rides through short cuts. For longer ones, order from **Power
plant** on the Parts tab: a transfer switch with a diesel generator, a floor UPS
with battery cabinets, fuel tanks, and a transformer for the large medium
voltage plans. Put them down from the Inventory (switches, UPS and batteries
indoors; the rest in the yard), then open the Power window's **Chain & fuel** tab
(or click one) to see what feeds what. At the Engineer and Expert levels you
choose each feeder there; at Expert the indoor ones need power trays. A
Technician's feeders are run for them. Order diesel by hand or let it top up.
Two panels with chains of their own make A and B sides.

**Upkeep and failing cables:** power and cooling equipment need checks and
servicing, and tanks need checks. Neglected power gear may fail just when the
lines do. Neglected cooling units do less, draw more and may break down, and a
cracked tank leaks. The Power window's **Upkeep** tab, and the **Upkeep** button
on a unit in the Cooling window, set how often your technician looks after each
piece, buy a service contract, and order jobs. Cooling units can be on, off or
**standing by** as spares. Cables fail now and then too, and a digger can cut a line. A
Technician's are replaced for them; an Engineer is told which one to replace on
the **Cables** tab; an Expert sees only the symptom, and tests or swaps.

**Naming racks:** type a name in the box at the top of the rack window. Empty
the box to go back to its number.

**Where things come from:** parts and things to build say which mod added them,
in their details and when the pointer is on them in a list.

**Moving things:** click a rack in the map and press **Move rack**, or open the
panel and press **Move panel**, then point at the new place. Press `R` to turn a
rack; turning it where it stands is instant and free. A server, switch or power
strip has a **Move** button in the rack window: pick a unit or side slot, in the
same rack or another. What is in a rack goes with it. A technician puts it up
again and re-runs its cables along the trays, buying longer ones if needed.
Before you commit, the game says what it costs and how many cables cannot reach;
those come out and become spares. Whatever is being moved is out of service
until the work is done. Racks with clients' equipment in them cannot be moved.

To see two racks already cabled, run:

```sh
opendc --start base:start/starter_room --commands docs/examples/racks.toml
```

Add `--commands docs/examples/power.toml` for backup power in front of them.

### Heat and cooling

*New in 0.4.0.* Servers heat the room. Every tile has air of its
own temperature, which walls hold back and equipment warms, and each region has
its weather. Press `F2` for the heat map, where the tile under the pointer
shows its temperature, and `F3` (or the snowflake button) for the **Cooling**
window. The bottom bar shows the temperature outside, the highs and lows of the
next 3 days and any heat wave on the way; turn it off in Settings. Days are
warmer or colder than usual for the season, by up to 4 °C.

- A machine that takes in warm air first complains (above 27 °C; a server only
  through IPMI), then runs its
  fans fast and uses more power (32 °C), then slows down (37 °C), and at last
  switches off until the air has cooled (above 42 °C). Long heat wears drives.
- **Wall fans** move heat out while it is cooler outside. **Through-wall units**
  are complete air conditioners. **Wall coils** and floor-standing **CRAC** units
  need lines to a **condenser** in the yard or on the roof. **Rooftop units** are
  all in one on a roof: no floor, no ground, but less for the money.
- Give each fan or unit a circuit from a panel in the Cooling window, along power
  trays. At the Technician level of cooling the lines to a condenser run by
  themselves; otherwise lay **pipe hangers** from the coil to an outside wall.
  The same goes for water pipes. A unit in the yard is fed along the power
  trays to an outside wall.
- **CRAC** and CRAH units cool their whole walled room, the nearest tiles first,
  and no other. **Cold ducts** with supply vents and **hot ducts** with return
  vents take their air further: another room wants both. A **wall with a
  grille** lets their air through too. At the Technician level of cooling you
  place the vents and the ducts run themselves.
- Face racks into **cold and hot aisles**, close empty rack spaces with
  **blanking panels**, close off aisles with **curtains** or **panels**, or have
  a CRAC blow through **perforated tiles** in a raised floor. This pays off with
  **cabinets**: **open frames** let much of their hot air back to the front. An
  aisle you close in wants a vent or perforated tiles of its own.
- Each walled room is held at a temperature and humidity. Technician is
  automatic; Engineer picks cold, colder or coldest; Expert may also set the
  figures. Colder leaves more margin and costs more power.
- **Chilled water** for bigger rooms: computer room units that take water,
  chillers (air or water cooled), **cooling towers**, **dry coolers**,
  **pumps** and tanks, joined by supply and return **pipes**. Chillers, towers
  and dry coolers can stand on the roof where a roof model is sold. A packaged
  chiller with its own pump is the easy start; a loop built from parts costs
  less to run and can have a spare pump. The Cooling window's **Water** tab
  shows each loop.
- In cold weather dry coolers and towers cool the water with little power.
  Towers and **evaporative coolers** use water from a **water connection**
  (Utilities window), with tanks to ride out an outage.
- **Heat waves** come in summer, forecast a few days ahead. Cooling without
  room to spare will not keep up.
- For dense racks: **in-row coolers** among them, **rear doors** that cool a
  rack's air as it leaves, and **cold plates** in servers, fed through a rack
  **manifold** and a **coolant unit**. Very hot processors want one of these or
  very cold air, and some clients pay well for them.
- Rooms have a **humidity**. Too dry or too damp, parts fail more often.
  Computer room units, humidifiers and dehumidifiers hold it; at Technician it
  looks after itself.
- Power use effectiveness (**PUE**) is shown; you pay for it in the power bill.
- The levels (Technician, Engineer, Expert) can now be set apart for power,
  cooling, cabling, the network (since 0.5.0), servers and drives, and business
  chores.
- In the starter room, a Technician begins with a through-wall unit in the store,
  an Engineer with a coil and condenser, and an Expert with nothing. A game saved
  before 0.4.0 gets one free unit in the store and opens paused: heat counts at
  once.

The figures and what they leave out are in [the cooling values](docs/COOLING.md).
`--commands docs/examples/water.toml` shows a chilled water loop, and
`docs/examples/liquid.toml` a manifold, a rear door and an in-row cooler, and
`docs/examples/ducts.toml` ducts into a second room.

### Servers that go wrong: IPMI and hot-swap

*New in 0.4.0.* A server in a pool can **hang**, and **power
supplies and fans** can die as well as drives.

- Most server boards have **IPMI**, a management controller. Some have a port
  of its own, others share the board's second network port. Cable that port to
  a switch. At the Technician level of cabling this happens by itself, when a
  switch port is free. The cheapest desktop-style boards have none.
- **With IPMI** a hung server is restarted at once, a failing supply or fan
  gives a few days' notice, reboots, reinstalls and console requests from
  clients with whole servers are quicker and done from the desk, and you can
  read each server's temperature.
- **Without it** the technician walks over to restart a hung server, a dead
  part that does not stop the server is found on the morning round, those
  client requests need the technician, and no temperature is shown until the
  server is hot. Some tools you have bought, and free Technician chores, still
  handle their requests by themselves.
- Some clients who rent a **whole server** insist on IPMI.
- A dead supply needs a **spare** of the same kind from the shop. Fans come out
  of the technician's box for a small charge. A server with a dead fan runs as
  if its air were 12 °C warmer.
- Cases with **hot-swap** bays let the technician change drives, supplies or
  fans while the server runs. Otherwise the server is off during the work. A
  supply can only be changed live when another is fitted. The part list in the
  builder says what each case and board has.
- Heat makes supplies and fans die two or three times as often, as it does
  drives.

### Selling

Open **Business** (`T`) once a server is running and online.

1. **Pools:** make a pool and choose its system: whole servers, virtual servers,
   web hosting, game servers, email, cloud object storage, managed databases or
   storage. Systems differ in how their licence is counted (per
   server, core, client or terabyte). Choose a RAID level and whether to keep hot
   spares, then add servers. Installing takes a while. A pool can sell more than
   its servers have; busy hours may then run slow.
   **Arrays...**, in the server builder or on a delivered server, groups drives
   into several arrays, each with its own RAID level. An array can be set to hold
   **backups only**. Backups go to another server first; a copy on the same
   server comes back faster, but now and then is lost along with the original.
   A delivered server's arrays can be changed only while it is empty.
2. **Plans:** start from a ready-made plan, then set its price, size, limits,
   add-ons, discounts and promotion. Click any price to type it. The window shows the going rate. When you
   change a plan, clients can keep their old prices. A plan can also be sold cut
   down for less or with paid upgrades. Traffic can be unmetered, a monthly
   allowance, or burstable: billed only if the 95th percentile of the month is
   above the committed rate. Disk space is sold as **NVMe**, **SSD**, **hard
   disk** or a mix. NVMe space will do for a client who wants SSD, and either
   for one who wants hard disk, but never the other way round. NVMe drives are
   set up as arrays of their own.
3. **Clients** sign up by themselves when a plan suits them. Virtual servers and
   services start on their own if the pool has room. A plan can ask you to
   approve each order.
   Now and then a client's monthly payment fails: last month's money is taken
   back and their bill grows until they pay. **Suspend** them and they usually
   pay much sooner. A suspended client is not billed but pays a late fee for each
   week, keeps their room, and may walk away without paying. Left connected, most
   take their time. On the **Clients** tab you can buy auto-suspend, which cuts
   off anyone 1, 2 or 3 months behind.
4. **Tickets:** clients ask for help. The support desk does remote work and the
   technician hands-on work. Set which come first, and pay to automate some. To
   answer tickets yourself, click one and pick an answer; you can also stand the
   company desk down so that they wait for you.
5. **Contracts:** take work from the job board, or bid for the bigger jobs: name
   your price and see the chance of winning. *Hosting* and *storage* set room
   aside in a pool, pay by the day and promise an uptime; missing it costs
   credits. *Batch* work runs on whatever a pool is not using and pays when it is
   done, with a bonus for haste. Clients you serve well come back with renewals
   and more work.
   Clients with **managed support** pay more and open fewer everyday tickets,
   but are owed an answer twice as soon, and mind a late one twice as much.
   Maintenance falls due every two weeks: leave it overdue and their system
   goes down. Each support desk can look after 15 of them (the company's own
   counts as one; a senior agent adds 26). Beyond that they all grow unhappy.
   Well looked after, they grow happier and are half as likely to leave.
6. **Staff** (its own window, `Shift`+`T`): hire support for day or night,
   technicians, logistics, sales and researchers. Wages are paid each day.
   **Research** (its own window, `F4`) lists the lab's projects, what each needs
   and what it opens. The **Finance** window (`F`) has three tabs. **Rivals** lists the companies that compete with you and the clients who left,
   with offers (and discounts) to win them back.
   **Bank** lists the loans the bank offers as your reputation level grows,
   and those you are repaying. Miss five days in a row and the bank takes
   what is owed, with a penalty, and lends nothing for a while.
   **Ads** sets a daily advertising budget for each kind of client you can
   reach. More spending brings more shoppers of that kind, a little less for
   each coin, and a large budget draws larger clients.
7. **Overview** shows your reputation, the accounts and why shoppers went
   elsewhere.

To play on more than one computer, open the saves window, press **Saves
folder...** and pick a folder in Google Drive, Dropbox or the like, on each
computer. Saves are not moved for you. Keep the game up to date on both, with the
same mods, play on one at a time, and let the folder finish updating before you
switch. If the folder cannot be found, the game uses the usual one and says so.

The **Monitor** (`I`) charts the last 3 days hour by hour: cash, profit over the
past 24 hours, PUE, and the load on the electricity supply and the internet
lines as shares of what they can carry. It shows **client uptime** over the last 30 days: how much of
the time owed to clients they were served, and how long a day, month and year of
that would be down. It also lists what needs attention and each server's load.

When a drive dies, the technician fits a spare from the store and the array is
rebuilt. Order spares from the pool's server or keep them in stock. The new game
screen sets how often drives fail: at a realistic rate you will rarely see one.

**Drives wear.** Old hard disks and well-written SSDs fail more often, and a
used drive arrives with a random number of hours (and, for an SSD, of writes) on
it. **Drive health**, on a pooled server or on a spare in the inventory, shows
each drive's figures. **Change for a spare** replaces one before it dies: if
other drives have its data (a mirror, parity or an idle hot spare) the server
stays up while it is copied; if not, the server is off while the drive is
cloned, longer for a bigger drive. The old drive returns to the store with its
wear, to use again or throw away. **Drive health** has a toolbar button of its
own (a hard disk). A spare of the same kind of drive (medium, connection, size,
capacity and grade) stands in for another, new or used: a used spare replaces a
new drive and the other way round, and the one with the least wear goes in
first. The server keeps the speed and failure rate of the drive it was designed
with. For a dead drive with no spare, Drive health offers a new and a used one;
the **Drives** and **Power supplies** lists on the Parts tab of the Servers
window sell any drive or power supply as a spare, new or used (the *New or used*
filter). How much you are told depends on the complexity level:

| | Technician | Engineer | Expert |
|---|---|---|---|
| Hours and writes | yes | yes | yes |
| Bad sectors before a drive dies of wear | always | sometimes | no |
| Worn and failing drives under Problems | yes | yes | no |
| Technician changes them unasked (optional) | yes | no | no |

A new or sound drive can still die with no warning at any level. You choose the
hours and the SSD wear at which a drive counts as worn.

A little padlock in the parts lists marks what your reputation has not unlocked
yet.

For **colocation**, open a rack, switch on *Rent out free space* and sell a
colocation plan. The client's equipment comes by truck, and the technician racks
and cables it if a free power outlet, a free switch port, trays and cable money
allow. Their equipment is new, so it needs a router to get online. A client you
suspend for not paying has their machines switched off until they pay or you
resume them; then they start up again. For a private cage, close in floor with the cage fence and its door, put
empty racks inside and rent them out.

### Finding things

Long lists have a search box, filter buttons and a sort button: the parts
catalog, part orders, the server builder and designs, the inventory, your plans,
ready-made plans, clients, offers and contracts, tickets, operating systems,
utility plans and saved games. Type any words in the box to keep the lines that
have all of them. Click a filter to step through its choices; click past the last
to see everything again. The **x** button clears the search and filters.

### Brands and used gear

Hardware comes from makers with budget, mainstream and premium lines. They differ
in price, power draw, delivery time and what they can do. Gear marked **used** is
second hand and refurbished: it costs less and arrives within hours, and is
mostly older and thirstier. Premium gear often needs a better reputation.

Money settles every day, and electricity is billed by what your equipment draws.
Better reputation brings larger clients and lets you buy high-end parts. It
comes in levels of 1,000 points: fill one and you start the next. A level you
have reached is never lost, though its points can all go. Each level takes
longer than the one before, at least three game months for the first. After
outages, late work or lost clients, reputation comes back slowly at first. Without
money, suppliers stop taking orders, and after weeks unpaid the utilities are cut
off until you pay.

To see a company already selling, run:

```sh
opendc --start base:start/starter_room --commands docs/examples/racks.toml \
    --commands docs/examples/business.toml
```

Floored tiles count as indoors. Trays only go indoors, and under-floor trays need
a raised floor.

## Saving

Press `L`, or Save or Load on the pause menu (`Esc`), to save and load by name. `F5` quicksaves and `F9`
loads the quicksave. A game in progress is also saved to `Autosave` every five
minutes and when you quit. Loading always leaves the game paused.

Saves are kept in:

- **Windows:** `%APPDATA%\OpenDC\saves`
- **macOS:** `~/Library/Application Support/OpenDC/saves`
- **Linux:** `~/.local/share/opendc/saves` (or under `$XDG_DATA_HOME`)

For a portable copy, put a `saves` folder or an empty `portable.txt` file beside
the program, and saves stay there. The environment variable `OPENDC_SAVES` names
any other folder.

Newer builds load saves from older ones, back to 0.1.1. An older build cannot
load a save from a newer one.

A save also loads after the game's data or your mods have changed, as long as
everything the game in it uses, such as its hardware and kinds of client, is
still there. The game tells you when they differ. If something is missing, it
says what and leaves the save alone. Keep a copy of a save you care about
before changing mods: if a change goes further than adding things or adjusting
numbers, the loaded game may not behave.

## Settings

Press `O` or the gear button at the left of the toolbar. Its tabs:

- **General:** the complexity of each part of the game, with a **Global** row
  that sets them all; what to do **On Alert** (Ignore, 1x Speed or Pause); and
  **Pause on Join**, which starts a new game paused.
- **Customization:** company and data center name, building colors, cable
  colors, and whether room names are Shown, Outlined or Hidden.
- **Graphics:** FPS limit (the game draws at that rate all the time, so panning
  is smooth), V-Sync, Show FPS, Reduce FPS When Idle (30 frames a second once a
  paused game has been left alone for two seconds), Reduce FPS in Background
  (30 frames a second while the window is not in use), Resolution
  and **UI Scale**. UI Scale follows your display, or type any size from 50% to
  500% in steps of 10 and press `Enter`. A size that may be hard to use goes
  back after ten seconds unless you keep it.
- **Locale:** the language (the computer's unless you pick one), currency and
  units. Eleven languages ship; a text that a language file lacks shows in English.
- **Accessibility:** Weather Flashes, Colorblind Mode and the Day/Night Cycle.
- **Sound:** the Music jukebox, and a Master Volume that multiplies everything,
  music and effects volumes, a volume for each kind of effect, and whether the
  main menu has music.
- **Saving:** autosave, how often, how many are kept, and Autosave on Exit.
- **Keybinds:** a Primary and a Secondary key for each action, alone or with
  `Ctrl`, `Shift` or `Alt`. A key another action has is refused, naming it.
- **Updates:** Auto Check, Auto Install, Stable or Testing, the update address,
  and Check for Updates.

Settings are saved in `settings.toml` in the folder above `saves` (for example
`%APPDATA%\OpenDC`), or beside the program in a portable copy.

## Music and sound

OpenDC has 100 tracks, ten of each kind: jazz, ambient, synth-funk, Celtic and
folk, classical, reggae, pop, rock, techno and synthwave, in a 16-bit style,
with 8-bit effects. All of it is made by the game's code as it plays; nothing is
recorded. The classical tracks are themes from out-of-copyright works, arranged
for the game ([credits](docs/MUSIC.md)); everything else is original. The
**Sound** tab of Settings holds:

- **Jukebox:** play, pause, skip, shuffle, switch each kind of music on or off,
  search and sort the tracks, and play or leave out single tracks.
- **Sound:** volumes for music and effects, switches to turn them off, and
  which effects are heard: interface, building and money, alerts, tickets and offers, and the
  world (server fans, generators, trucks and crews, louder when in view).

To add music of your own, put OGG Vorbis files in the `music` folder that the
jukebox names, beside `settings.toml`, and start the game again. Files in
folders called `jazz`, `ambient`, `funk`, `celtic`, `classical`, `reggae`,
`pop`, `rock`, `techno` or `synthwave` join that kind; the others are listed as
**Added**. Mods can bring music too. The browser demo is silent.

`opendc --export-music <folder>` writes the built-in tracks as WAV files. With
100 tracks this takes a while and a few gigabytes.

## Controls

The toolbar along the top does most of this too; rest the pointer on a button to
see what it does and its key. From the left: Settings; pause and the three
speeds; building (Build, Planning, Utilities, Power, Cooling, Servers, Racks,
Blueprints, Inventory); the company (Business, Staff, Finance, Research,
Company, World map); keeping watch and help (Monitor, Problems, Messages, Parts
catalog, Notes, Tutorial, Glossary); and the view. New Game, saving and loading,
Mods, Feedback and Credits are on the main menu, and saving, loading, Mods and
Feedback on the pause menu (`Esc`). Drag a window by its title bar.

Every key below can be changed in the **Keybinds** tab of Settings, to any key
alone or with `Ctrl`, `Shift` or `Alt` held, two keys for each action. A key with
`Shift` held that has nothing of its own does what the key alone does; with
`Ctrl` or `Alt` it does only what it is bound to.

| Input | Action |
|---|---|
| `Space` | Pause or resume |
| `1` / `2` / `3` | Normal, 3x or 10x speed |
| Left click or drag on the map | Use the chosen tool |
| `Ctrl` (`Cmd` on macOS) + click or drag | With no tool: pick racks on the map, or equipment in the rack view, for bulk cabling |
| `Z` | Planning mode |
| `Shift` + click or drag | Plan what the click or tool would do |
| `G` | Build window |
| `U` | Utilities window |
| `V` | Servers window |
| `K` | Racks window; finishes choosing a cable's way |
| `J` | Inventory |
| `P` | Electrical panel window |
| `T` | Business window: overview, pools, plans, clients, tickets and contracts |
| `Shift`+`T` | Staff window |
| `F` | Finance window: the bank, ads and rivals |
| `F4` | Research window |
| `H` | Company window: every site |
| `M` | World map |
| `Shift`+`B` | Blueprints |
| `Shift`+`N` | Notes |
| `I` | Monitor |
| `L` | Save and load window |
| `F5` / `F9` | Quicksave, load the quicksave |
| `F1` | Tutorial |
| `Shift`+`F1` | Glossary: the words of the trade, searchable |
| `X` | Switch between building and removing |
| `B` | Parts catalog |
| `Y` | Problems: everything that is wrong, with a way to each |
| `Shift`+`Y` | Messages: what the bottom bar said lately |
| `Ctrl`+`K` | Go to: type part of a window's name |
| `Ctrl`+`Z` or `F6` / `Ctrl`+`Y` or `F8` | Undo / redo |
| `F2` / `F3` | Heat map / Cooling window |
| `O` | Settings |
| `Ctrl`+`0` (`Cmd`+`0` on macOS) | Interface size back to automatic |
| Right or middle drag, `WASD`, arrow keys | Pan; a right click during a tool drag cancels it |
| Mouse wheel, trackpad scroll, `+` / `-` | Zoom; over a list, the wheel scrolls it |
| `Q` / `E` | Rotate the view |
| `R`, `Shift`+`R` | Turn the rack you are placing (`R` by default) |
| `C` | Walls: cutaway, full height, hidden |
| `N` | Day and night tint on or off |
| `Home` | Reset the view |
| `Esc` | Cancel a drag, else put the tool away, else close the front window, else stop lighting a cable, else open the pause menu (and close it again) |

## Download

Get the newest build from the
[Releases page](https://github.com/AntiSyntax0/OpenDC/releases). No sign-in is
needed. Builds marked **Pre-release** (such as `OpenDC 1.0.0, test build N`) are
made from every change that passes its checks, so expect rough edges. Only the
ten newest are kept. For something steadier, take the
[latest stable release](https://github.com/AntiSyntax0/OpenDC/releases/latest).
Stable releases are versions ending in `.0`, such as 1.0.0. The versions in
between, such as 1.0.1, come out as test builds only.

### Windows (x86-64)

Run `OpenDC-windows-x86_64-setup.exe`. It installs for you alone, with no
administrator prompt, and adds a Start menu entry and an uninstaller. If
SmartScreen appears, choose *More info → Run anyway*.

### macOS (Apple Silicon)

Open `OpenDC-macos-arm64.dmg` and drag **OpenDC** onto **Applications**. Try to
open it once, then go to *System Settings → Privacy & Security* and choose
*Open Anyway*. Or, in Terminal, run
`xattr -dr com.apple.quarantine /Applications/OpenDC.app`.

### Linux (x86-64)

Needs glibc 2.35 or later (Ubuntu 22.04, Debian 12, current Fedora) and a
graphics driver with Vulkan or OpenGL.

| Download | How to use it | Updates |
|---|---|---|
| `OpenDC-linux-x86_64.run` | `sh OpenDC-linux-x86_64.run` installs to `~/.local/opt/opendc` with a menu entry. Remove it with `~/.local/opt/opendc/uninstall.sh`. | In the game |
| `OpenDC-linux-x86_64.AppImage` | Make it executable (`chmod +x`) and run it. Nothing is installed. | In the game |
| `OpenDC-linux-x86_64.deb` | `sudo apt install ./OpenDC-linux-x86_64.deb` | Install a newer `.deb` |
| `OpenDC-linux-x86_64.rpm` | `sudo dnf install ./OpenDC-linux-x86_64.rpm` | Install a newer `.rpm` |

An AppImage may need FUSE; without it, start it with
`APPIMAGE_EXTRACT_AND_RUN=1` (it cannot update itself that way).

### Portable copies

`OpenDC-windows-x86_64.zip`, `OpenDC-macos-arm64.tar.gz` and
`OpenDC-linux-x86_64.tar.gz` need no installing: unpack one into a folder of your
own (not `Program Files`) and run it. On macOS, then move `OpenDC.app` in Finder.
Keep the `mods` folder beside the program.

Uninstalling leaves your saves, settings and your own mods.

The builds are not signed by a registered developer, which is why your system
warns you. Only bypass the warning for a build you downloaded from this
repository.

## Updating

The game updates itself. Open **Settings → Updates**.

- **Auto Check:** *On Launch* (the default) looks when the game starts and asks
  first; *Automatic* also looks every 15 minutes while you play; *Manual* looks
  only when you press **Check for Updates**. A check asks GitHub for the list of
  releases.
- **Version:** *Stable* (the default) offers only stable releases. *Testing*
  offers the newest build, whether a test build or a stable release.
- **Update URL (Git):** to follow a fork, enter its address, such as
  `https://github.com/owner/name.git`, and press **Apply**. Updates are programs
  that run with your access, so **only use a repository you trust**. Downloads
  are checked against the release's SHA-256, but releases have no signature of
  their own.
- Saves, settings and mods you added stay as they are. If a new build cannot
  load your saves, the game says so first and copies them to `save-backups`
  beside the `saves` folder. It never installs such a build without asking.
- The build you replace is kept (`previous-version`, or `OpenDC previous.app`
  beside the app), and **Revert Update** returns to it.

Downloads made by the game itself are not marked as coming from the internet, so
macOS and Windows should not ask you to allow each update. Antivirus tools or
workplace rules can still step in. From a terminal, `--check-update`, `--update`
and `--rollback` do the same. The Windows program opens no console, so send its
output somewhere to see it: `opendc.exe --check-update | more`. While it runs as
a window it logs to `opendc.log`, in the folder that holds `settings.toml`.

If you maintain a fork, turn on GitHub Actions in it: its pushes to `main`
publish test builds there, and its `v*` tags publish stable releases. To make it
the default for your players, change `DEFAULT_REPO` in
`crates/opendc/src/update/mod.rs`.

## Mods

The base game is itself a mod, in [`mods/base`](mods/base). You can write mods
that add hardware, things to build, contracts and more, repaint the art, and run
sandboxed Luau scripts. The **Mods** window (`M`) turns mods on and off, puts
them in order and shows where to put your own. Two examples come with the game,
off until you turn them on: painted walls and a town fair with a script. See the
[modding guide](docs/MODDING.md). The browser demo has only the base game.

## Build from source

Install [Rust](https://rustup.rs); `rust-toolchain.toml` selects the version. On
Windows you also need the Visual Studio C++ build tools, and on macOS the Xcode
command line tools. On Ubuntu or Debian:

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-0 \
    libx11-dev libxcursor-dev libxrandr-dev libxi-dev libwayland-dev libvulkan1 \
    mesa-vulkan-drivers libasound2-dev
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

The website is a folder of static files. `web/build.sh dist/web` builds the page
about the game, from [`web/site`](web/site). The browser demo that goes in
`demo/` is built from the 0.2.0 release by that release's own script, and newer
code is not built or checked for the browser. To build it, check out the tag in
another folder (`git worktree add ../opendc-demo v0.2.0`) and run its
`web/build.sh`; that needs the `wasm32-unknown-unknown` target and the
`wasm-bindgen-cli` of the version in its `Cargo.lock`. With the demo copied into
`dist/web/demo`, `node web/smoke.mjs dist/web screenshot-web.png` checks both in
headless Chrome.

A push to `main` publishes it to GitHub Pages once every check has passed, and
publishes the builds as a test release. A `v*` tag publishes a stable release.
`cargo run --release -- --demo` shows the demo's interface in a window.

Run with `--help` for all options.

## License

- Code and base game data: [GPL-3.0-or-later](LICENSE).
- Art and audio made for OpenDC, including sprites generated by its code:
  [CC BY-SA 4.0](LICENSE-ASSETS).
- Mods that contain only their own data, art and scripts may use any license their
  authors choose. Material copied from OpenDC keeps its original license.
