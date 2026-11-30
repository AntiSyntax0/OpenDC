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
| Past a rack, along its sides | 120 |
| Through a rack, front to back | 40 |
| A door | 100 |
| A curtain (containment) | 25 |
| A containment panel | 4 |
| A wall | 4 |

- Out of the building: 60 W/K through a missing wall, 8 through a door, 2 through
  a wall, and 0.6 through the roof over each tile.
- The building's own heating keeps every tile at 18 °C or more.
- Servers and switches give all they draw as heat, into the tile **behind** their
  rack. UPS units lose 6% of their load as heat, transformers 2% and transfer
  switches 0.5%.

## What a machine takes in

A rack takes air from the tile in front of it. Some of the hot air behind comes
round: 5% of the difference with a full rack, up to 40% with an empty one, and
3% with **blanking panels** fitted ($8 for each empty rack unit).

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

Units that work on chilled water are [further down](#chilled-water).

- A unit starts to work above the temperature its room is set to and works flat
  out 3 °C above that. A fan starts 1 °C sooner.
- A unit takes heat from the tiles up to two steps away with no wall in between.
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

### Room settings

A room is what walls and doors close in. Curtains and containment panels do not
make a new room.

| Cooling level | Settings |
|---|---|
| Technician | Automatic: 22 °C |
| Engineer | Cold 24 °C, colder 21 °C, coldest 18 °C |
| Expert | Those, or any temperature from 18 to 30 °C |

A room that has not been set is held at 22 °C.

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
  keeps going. Pumps are serviced and repaired like the power gear.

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
