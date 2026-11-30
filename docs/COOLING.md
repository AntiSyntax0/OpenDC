# Cooling values

What the game does with heat and cooling, and where it simplifies. **This is a
game. Do not design a real installation from it.** The figures were chosen to be
plausible and to play well. Unlike [the electrical values](ELECTRICAL.md), they
have not been checked against references.

## The air

- Every indoor tile has air of one temperature. There is no height: hot air does
  not rise and a ceiling does not trap it.
- A tile holds 60 kJ for each degree. A minute is worked out in four steps.
- Heat passes between neighboring tiles, in watts for each degree:

| Between two tiles | W/K |
|---|---|
| Nothing in the way | 500 |
| Past a cabinet, along its sides | 120 |
| Through a cabinet, front to back | 40 |
| Past an open frame, along its sides | 300 |
| Through an open frame, front to back | 200 |
| A door | 100 |
| A curtain (containment) | 25 |
| A containment panel | 4 |
| A wall | 4 |
| A wall with a grille | 300 |

- Out of the building: 60 W/K through a missing wall, 8 through a door, 2 through
  a wall, and 0.6 through the roof over each tile.
- The building's own heating keeps every tile at 18 °C or more.
- Servers and switches give all they draw as heat, into the tile **behind** their
  rack. UPS units lose 6% of their load as heat, transformers 2% and transfer
  switches 0.5%.

## What a machine takes in

A rack takes air from the tile in front of it. Some of the hot air behind comes
round, as a share of the difference between the two:

| | Cabinet | Open frame |
|---|---|---|
| Full | 5% | 20% |
| Empty | 40% | 55% |
| With **blanking panels** ($8 for each empty rack unit) | 3% | 18% |

**Cabinets** are closed at the sides, so hot and cold aisles and containment pay
off with them. **Open frames** mix the air. They do well enough with a light load
or in a cold room.

| Intake above | What happens |
|---|---|
| 27 °C | The game says the machine is warm. For a server this takes IPMI. |
| 32 °C | Fans run fast: 10% more power. It is told in the news. Long hours wear drives. |
| 37 °C | The processor slows down: less power, and hosted clients get half the service. |
| 42 °C | The machine switches off. It comes back below 35 °C. |

A stage is left once the air is 0.5 °C cooler than where it starts. Drives,
power supplies and fans fail twice as often the day after more than an hour of
fast fans or worse, and three times as often after more than six hours. Heat
destroys nothing outright.

A server with a dead fan goes through these stages as if its air were 12 °C
warmer than it is.

## Outside

Each region has a mean temperature for each month and a swing between the coldest
hour (05:00) and the warmest (15:00). These are the `climate` of a `region` in
[`standards.toml`](../mods/base/data/standards.toml). The same place says how
far the **wet bulb** is below the air at 25 °C (6 °C in North America, 5 °C in
Europe). It is the temperature a wet surface can cool to. The gap is smaller in
cold air.

### Warmer and colder days

- Days differ from what is usual for the season by up to 4 °C: spells drift up
  to 3 °C either way, taking a new course every 3 days, and each day is up to 1
  °C off that. The weather bar's forecast for the next 3 days is what happens.

### Heat waves

- Each year has one or two, in the warm months. A year's wave that would have
  fallen before the game started is skipped.
- A wave lasts 4 to 8 days and adds 8 to 12 °C at its height. The first and
  last days add two thirds of that.
- The news forecasts a wave 4 days ahead, and the Cooling window shows it.
- With outages turned off there are none.

## Fans and air conditioners

| Kind | Where | Needs |
|---|---|---|
| Wall fan | On an outside wall | A circuit. Moves heat only while it is cooler outside. |
| Through-wall unit | On an outside wall | A circuit |
| Wall coil (split system) | On any indoor wall | A circuit, and lines to a condenser |
| CRAC unit | On the floor | A circuit, and lines to a condenser |
| Condenser | In the yard, or on a roof (roof models) | Nothing of its own |
| Rooftop unit | On a roof | A circuit |

Units that work on chilled water are [further down](#chilled-water), and
in-row coolers and rear doors [after them](#liquid-and-close-cooling).

- A unit starts to work above the temperature its room is set to and works flat
  out 3 °C above that. A fan starts 1 °C sooner.
- A fan, and any unit but a CRAC or CRAH, takes heat from the tiles up to two
  steps away with no wall in between.
- A **CRAC** or **CRAH** unit cools its whole walled room, and past a curtain or
  panel only by a [vent](#ducts-and-vents). See below.
- A CRAC unit on a raised floor blows through the **perforated tiles** that share
  the space under the floor with it, wherever they are. The space is open under
  curtains and panels but not under walls or doors.
- No unit blows air colder than 16 °C.
- Above 32 °C outside, equipment that gives its heat to the air outdoors gives
  2% less for each degree, down to half. This covers condensers, through-wall and
  rooftop units and air cooled chillers. In a heat wave it matters.
- A condenser serves as many indoor units as it has connections. If they could
  ask for more than it can give off, each gets less in proportion.
- A unit draws its most at full work and a tenth of that with nothing to do.
- Each degree a room is set below 22 °C makes compressors draw 3% more for the
  same work, and each degree above 3% less, but never more than the unit's
  rating.
- A rooftop unit gives less than a roof condenser and coil of its price. It is
  meant to: a system built from parts pays off.

### How far a room unit reaches

- A CRAC or CRAH with no raised floor reaches every tile of its room that air can
  walk to: nothing with a wall, curtain or panel across it. A **wall with a
  grille** lets it through, and counts as three tiles of the way.
- What it takes off is shared out between those tiles. A tile's share falls
  with its distance (in proportion to 1 / (3 + tiles)), so far corners lag, and
  grows with how warm it is above 14 °C, so a hot spot gets more.
- It works as hard as the air it reaches asks, near tiles counting for the most.
  Air that it gets to only through a grille or a duct is looked at by itself, so
  that a cool room round the unit does not hide a hot one next door.

### Ducts and vents

- **Cold ducts** with **supply vents**, and **hot ducts** with **return vents**,
  hang overhead. A finished duct that runs over a unit's tile joins that unit to
  every vent on it. Ducts touching tile to tile are one duct, and cross walls.
- Round each vent the unit reaches as it does round itself, but no further than
  walls, curtains and panels allow.
- A room other than the unit's own needs **both** a supply and a return that
  reach the same unit. With only one sort it gets 40% of the good.
- In the unit's own room, such as a hot aisle closed in with panels, one vent is
  enough: the rest of the way the air goes through the room.
- At the Technician level of cooling you place vents and the ducts run
  themselves, at the price of the ducts. A vent goes to the same unit as the
  other sort of vent in its room, or else to the nearest. Engineer and Expert
  lay every length.
- Ducts do not wear, and the game leaves out their size, their pressure and any
  extra fan power.

### Room settings

A room is what walls and doors close in. Curtains and containment panels do not
make a new room.

| Cooling level | Settings |
|---|---|
| Technician | Automatic: 22 °C, 50% humidity |
| Engineer | Cold 24 °C and 55%, colder 21 °C and 50%, coldest 18 °C and 45% |
| Expert | Those, or any temperature from 18 to 30 °C and humidity from 25 to 75% |

A room that has not been set is held at 22 °C and 50%.

## Chilled water

Water that is made cold in one place is pumped to computer room units in
another. Everything joined by pipes is one **loop**.

| Kind | Where | What it does |
|---|---|---|
| Computer room unit (CRAH) | On the floor | Cools the room with the loop's water. On a raised floor it works like a CRAC unit. |
| Air cooled chiller | Yard, or roof (roof models) | Chills water, giving the heat to the air |
| Packaged chiller | Yard | The same with its own pump. Draws more and costs more than parts bought separately, and has no spare pump. |
| Water cooled chiller | On the floor | Chills water with much less power. Needs a cooling tower. |
| Cooling tower | Yard or roof | Takes a water cooled chiller's heat, or cools the water itself in cold weather. Uses water. |
| Dry cooler | Yard or roof | Cools the water itself in cold weather. Uses no water. |
| Pump | Floor or yard | Moves the water. A loop needs one, or a packaged chiller. |
| Water tank | Yard | Keeps water for when the supply is out |
| Evaporative cooler | On an outside wall | A fan that blows outside air through wet pads. Uses water. |

### The loop

- A **pipe pair** is a supply and a return. A joint with only one pipe carries
  no water. A supply cannot be joined to a return.
- At the technician level of cooling pipes are run by themselves, both at once.
  At the other levels each is run on its own, along **pipe hangers** indoors to
  an outside wall or up to the roof. Between two things outdoors a pipe takes
  the shortest way and needs none.
- A loop carries no more than the least of what its **pumps** can move and what
  can be **made cold**. When the computer room units ask for more, each gets
  less in proportion.
- A second pump that is not needed is a spare: if one breaks down, the water
  keeps going.

This is simpler than a real plant. Pipes have no size, length or losses; one set
of pumps serves both the chilled water and the water going to a tower; and water
has no temperature of its own.

### Free cooling

Dry coolers and cooling towers cool the water without a chiller when it is cold
enough outside. They are used first, and the chillers carry the rest.

| | All they are rated for | Nothing |
|---|---|---|
| Dry cooler | at 8 °C outside and below | at 20 °C and above |
| Cooling tower | at a wet bulb of 7 °C and below | at 15 °C and above |

What a tower is not using this way is there for water cooled chillers. For each
kilowatt a chiller cools, the tower takes 1.15 kW. Above a wet bulb of 24 °C a
tower takes 2% less for each degree.

A chiller draws less in cold weather: its power changes by 2% for each degree
the air (air cooled) or the wet bulb (water cooled) is away from 20 °C or 18 °C,
within limits. A pump that is wanted draws at least 30% of its most.

### Water

- Towers and evaporative coolers use water. A tower evaporates 1.6 litres for
  each kilowatt hour of heat, and 70% of that when cooling without a chiller.
  Evaporative coolers use 1.5 litres for each kilowatt hour.
- Water comes from a **water connection**, ordered in the Utilities window like
  power and internet. It has a monthly fee, a price for what is used and a most
  it can bring, in litres a minute. It can fail like the other lines.
- **Tanks** fill from the line and are used when the line cannot keep up or is
  out. With no water, towers stop, and so does a water cooled chiller that
  depends on them. Evaporative coolers carry on as plain fans.
- Wet pads cool the air 80% of the way to the wet bulb.

## Liquid and close cooling

### In-row coolers

An in-row cooler is a slim unit that stands among the racks. One kind works like
a CRAC unit, with lines to a condenser; the other like a CRAH unit, with chilled
water. Like them it takes heat from the air up to two steps away, but it does not
blow under a raised floor. It uses less power than a room unit of its size.

### Rear doors

A rear door heat exchanger is fitted to a rack from the **Racks** tab, and piped
to the chilled water loop. It takes the rack's heat as it leaves the back, up to
35 kW, before it reaches the room.

### Cold plates

- A **cold plate** goes in a server in place of its processor cooler.
- The server's rack needs a **manifold**, piped with supply and return to a
  **coolant distribution unit** (CDU). The CDU needs a circuit, and is piped to
  the chilled water loop like a computer room unit.
- 70% of the server's heat goes into the water. The rest still warms the air.
- A CDU carries up to its rating. What it cannot carry goes into the air.
- With no coolant, a server with cold plates switches off within a minute. It
  comes back when the coolant does.
- A manifold's hoses go only to a CDU. A rear door is piped to the loop itself.
- A manifold or rear door is paid for as it is fitted and stays with the rack.
  It comes off only with no pipes on it. Neither can be fitted or removed in
  planning mode, and copies and blueprints leave them out.

The hottest processors (500 W) need a cold plate, or the biggest heatsink, which
makes the server run as if its air were 8 °C warmer.

## Humidity

Each room has a humidity, worked out once an hour.

- A building leaks: each hour a room goes 4% of the way to the humidity
  outdoors, which follows the month in each region. Winter air is dry in North
  America.
- **Wall fans** move heat only. They leave the humidity alone.
  **Evaporative coolers** make a room damp.
- Any cold coil dries air above 45% a little.
- **CRAC, CRAH and in-row units** hold the room at its set humidity, as far as
  their strength goes. **Humidifiers** raise it and **dehumidifiers** lower it,
  with more strength. Strength counts by the size of the room.
- Below 25% or above 70%, parts are under strain. A server or switch that spends
  six hours of a day in such air has drives, supplies and fans that fail half as
  often again the next day. Heat that does more takes the place of this. Nothing
  breaks at once.
- At the Technician level of cooling every room is held at 50%, with no
  equipment needed.
- The news tells of bad air when it begins, and again only after three good days.

## Maintenance

Every piece of cooling equipment wants looking after, and so do the water and
fuel tanks. What is fitted to a rack (manifolds and rear doors) does not. All
the figures here are made up for play.

- **A check** takes 10 minutes and costs nothing. It finds hidden faults and
  shows what condition a unit is in. **A service** takes 30 minutes to 2 hours,
  costs 0.5% of the list price (at least 20) and takes off the wear. Tanks are
  only checked.
- At the technician level for chores, everything is checked each month,
  serviced each quarter and repaired. Otherwise you set both schedules on each
  item (checks start monthly, service quarterly), order jobs yourself, or buy a
  service contract. The Cooling window's **Upkeep** button shows all of it. At
  the other levels, a unit's condition is shown as of its last check.
- **Wear** builds up each day a unit is installed: 0.4 of a day's wear, and up
  to 0.6 more for the share of the day it worked. A unit that is off, or that
  stood by all day, takes 0.1.
- After **120 days of wear** a unit does 1% less for each further 8, down to
  30% less, and draws 1% more for each further 12, up to 20% more. It cannot
  draw more than its rating.
- **The chance of a fault** each day is 0.015%, then 0.06% past 120 days of
  wear, 0.15% past 240 and 0.4% past 360. A unit with a fault does 30% less. A
  fault may stay hidden until a check finds it. Each day there is a 4% chance
  that the unit **breaks down** and stops until it is repaired. Repair costs
  10% of the list price (at least 60), and twice that once it has broken down.
- A **pump** with a fault stops at once, as before.
- A **cracked water tank** loses 0.5 litres a minute, which is drawn and paid
  for like other water. A **leaking fuel tank** loses 20 ml of diesel a minute.

## Spare units

A unit that takes power can be **on**, **standing by** or **off**.

- Units that are on each go by the temperature, so they share the work.
- One standing by draws 3% of its rating. A unit that cools or moves air starts
  when another such unit in its room fails (no power, no lines, no water or
  broken down), or when the air it senses is 3 °C over what the room is held to.
  It rests again once the air is within 1 °C and nothing has failed.
- A pump, chiller, tower, dry cooler or coolant unit standing by starts when
  another of its kind on the same loop fails. It does not start for load alone.
- Humidifiers, dehumidifiers and condensers cannot stand by.
- At the expert level for cooling, a room's units can **take turns**: each week
  the most worn unit at work changes places with the least worn one of its kind
  standing by.

## Lines and circuits

- **Lines** join a coil or CRAC unit to a condenser. At the technician level of
  cooling they run by themselves. At the other levels they go along **pipe
  hangers** indoors, to an outside wall or up to the roof. Lines are not
  modeled further: their length costs money and nothing else.
- A fan or unit is fed by **its own breaker** in a panel. The run goes along power
  trays. For a unit in the yard it follows them to an outside wall and goes on
  from there. The breaker must carry the unit's draw with a fifth to spare.

## PUE

Power usage effectiveness is what the electrical panels draw divided by what the
servers, switches and clients' equipment draw. It is shown in the Cooling window.
It matters only through the power bill. The game has no lights or offices, and
what UPS units and transformers lose becomes heat but is not charged as power, so
the figure here is kinder than a real one.
