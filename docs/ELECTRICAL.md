# Electrical and cabling values

What the game does with power and cables, where the numbers come from, and where
it simplifies. **This is a game. Do not design a real installation from it.**
References were looked up in November 2026.

## Mains

| | North America | Europe |
|---|---|---|
| Phase to neutral | 120 V | 230 V |
| Phase to phase | 208 V | 400 V |
| Frequency | 60 Hz | 50 Hz |
| Continuous load that draws no warning | up to 80% of a rating | up to 100% |
| A breaker never trips at or below | 100% | 113% |

These are fields of `region` entries in
[`standards.toml`](../mods/base/data/standards.toml).

- The 80% figure is the usual North American derating for continuous loads
  ([Raritan](https://www.raritan.com/blog/detail/rack-pdu-power-rating-vs.-load-capacity),
  [Austin Hughes PDU data sheet](https://www.austin-hughes.com/wp-content/uploads/2025/06/PD-IP-H16_20C13-4C19-Basic_MD-208V-D.pdf)).

## Breakers

Real breakers have a trip curve with a tolerance band. Two reference points:

- IEC 60898-1: must hold at 1.13 times the rating and trip within an hour at 1.45
  times ([Schneider Electric](https://www.se.com/za/en/faqs/FA369327)).
- UL 489, up to 50 A: holds 100% and trips within an hour at 135%; up to 30 A it
  trips within two to three minutes at 200%
  ([OptiFuse](https://www.optifuse.com/blog/ul-circuit-breakers/),
  [Schneider Electric](https://www.se.com/us/en/faqs/FA98008/)).

The game uses one fixed curve for each region, **faster than the limits above**,
so that overloads matter while you are watching:

- Each game minute above the hold level adds heat of
  `(load% squared - hold% squared) / 100`, at least 1. The breaker trips at 1200.
- At 500% or more it trips at once.
- Each minute at or below the hold level takes 30 away.

| Load | North America trips after | Europe |
|---|---|---|
| 101% | 10 hours | holds |
| 125% | 22 minutes | 43 minutes |
| 150% | 10 minutes | 13 minutes |
| 200% | 4 minutes | 5 minutes |

A tripped breaker stays off until reset. There is no magnetic curve type,
coordination between breakers, fault current, ground fault protection or ambient
temperature.

## Panels

- A panel's phases take its pole spaces in turn. A two-pole circuit uses two
  neighboring phases and a three-pole circuit all three.
- Each phase may carry the main breaker's rating, or the share of the utility
  supply if that is less: supply watts / (3 x phase volts).
- There can be several panels, one to a wall spot. Each has its own chain
  back to the utility. Sub-panels are not modeled.
- Panels fed by the same lines share the lines' capacity between them.

## The power chain

Utility line, transformer, transfer switch (a generator on its second input),
UPS, panel. Every piece is optional, and a first input with nothing chosen takes
whatever the utility lines bring. The catalog is in
[`power_units.toml`](../mods/base/data/power_units.toml); its prices, ratings
and delivery times are made up for play.

| What | In the game | In reality |
|---|---|---|
| Transformer | Needed only for medium voltage plans. No losses, no impedance. | It also loses a few percent and has to be sized for harmonics and inrush. |
| Generator start | Picks up the load about 1 game minute after being called. | Emergency systems of NFPA 110 "Type 10" must have power at the transfer switch within 10 seconds ([Cummins](https://www.cummins.com/sites/default/files/2019-04/FAQ_NFPA%20110%20Time%20to%20Readiness.pdf)). A game minute is the shortest step there is. |
| Going back | The transfer switch returns after the first input has been good for 5 minutes; the engine then cools for 5. | Both delays are adjustable settings. A 5 minute minimum cool down is commonly quoted; the return delay was not checked against a reference. |
| UPS | Takes over with no gap. Batteries empty by the energy drawn, and fill again in 4 hours. | Run time falls faster than energy alone says at high load, batteries age, and conversion loses some. |
| Battery run time | The 20 kVA unit holds 3 kWh: about 9 minutes at 20 kW. | Not checked against a particular product. |
| Rack UPS | A power strip with a battery. | |
| Fuel use | A straight line from the no-load to the full-load figure. | At full load the 20 and 60 kW sets burn about 1.6 and 4.8 US gallons an hour, as a [fuel consumption chart](https://hartfueling.com/wp-content/uploads/2025/10/Hart-Diesel-Generator-Fuel-Consumption-Chart.pdf) has it. The larger sets and the no-load figures are estimates. |
| Tanks | All tanks, with the generators' own, are one store. No pipes, no day tanks, and fuel does not go stale. | |
| Delivery | A day, or three while an outage of 4 hours or more is under way. | |

Not modeled: bypasses, paralleling generators, load banks, transfer switch
closed transitions, earthing, selective coordination, and arc or fault current.
Overloading a unit trips its own breaker by the same curve as any other.

## Outages

Each provider's power lines fail together, and so do its internet lines.
Different providers fail separately. How often depends on the lowest uptime the
provider's plans in use promise: `10 + min(s, 20) x 2 + (s - 20) / 4` outages
in ten game years, where `s` is how far the promise is below 100% in hundredths
of a percent (none of the last term below 20). Difficulty scales this: Easy
half, Hard 1.6 times, Sandbox none.

| Length | Share |
|---|---|
| 1 minute | 50% |
| 2 to 30 minutes | 30% |
| 31 minutes to 4 hours | 15% |
| 4 to 12 hours | 4.5% |
| 1 to 3 days | 0.5% |

These are paced for play and are not real reliability figures; a real promise
of 99.9% says little about how often or how long. A new game has 30 quiet days,
and a company saved before there were outages has 60. A server or switch takes
5 minutes to come back after losing power.

## Upkeep

Transformers, transfer switches, UPS units, battery cabinets, generators and
rack UPS strips need servicing. Gear starts with a quarterly service and a
monthly check. A check takes 10 minutes (5 for a rack UPS), is free and finds
hidden faults. Fuel tanks are only checked; one with a fault leaks. Cooling
equipment wears by the work it does: see [the cooling values](COOLING.md).

| What | In the game | In reality |
|---|---|---|
| Chance of a new fault, each day | By days since servicing: up to 35, 0.005%; to 100, 0.008%; to 200, 0.02%; to 400, 0.06%; later 0.15%. Batteries over 4 years old add 0.15%. A transformer has an eighth of it. | Made up for play. Makers set their own service intervals, and valve-regulated batteries are usually replaced after 3 to 5 years; neither was checked against a particular product. |
| Hidden faults | A faulty generator does not start, a faulty transfer switch does not change over, and faulty batteries hold 20%. An outage or a test finds the fault. Each day there is a 1% chance it shows by itself, and one in five of those drops the load. A faulty transformer is dead at once. | Faults take many forms, and many give warning signs. |
| Test run | 20 minutes (10 for a rack UPS), free. A generator burns 3 litres. | Real generator tests often run half an hour or more under load. |
| Test risk | At Engineer and Expert, a test that finds a fault in anything but a generator cuts what it feeds for 2 minutes. | |
| Servicing | 0.5% of the list price, at least 20. | Made up. |
| Repair or new batteries | A share of the list price: rack UPS 40%, UPS 20%, battery cabinet 70%, others 8%; at least 60. | Made up. |
| Service contract | 1% of the list price a month, at least 10. A visit every 91 days; faults are fixed 4 hours after they are found. | Made up. |

## Failing cables

Each installed cable has a chance of failing each day: copper patch cables
0.01%, fiber 0.007%, direct attach 0.005%, power cords 0.0035%, circuits and
supply cables 0.0008%, feeders 0.0003%. One network fault in three flaps (down
5 minutes in every 30) instead of going dead. Each utility line has a 0.008%
chance a day of being cut by a digger, scaled with outages by difficulty, for 4
to 20 hours. These rates are made up for play. A test takes 15 minutes, and a
cable swapped or a circuit moved is off for 2.

## Phase balance (Expert)

A panel counts as unbalanced when its busiest phase is more than 25% above the
average of the three and at least 40% of the rating. At Expert its main breaker
then holds only 90% before the trip timer runs. Real breakers do not work this
way: it stands for the extra heat and neutral current of an unbalanced board.

## Loads

- Power factor is taken as 1, so watts and volt-amperes are the same.
- A two-pole circuit's current is its watts over the voltage between phases. Its
  load is split evenly between its two phases on the panel.
- Neutral current is not worked out. On a three-pole strip, outlets take the
  three phases in turn and each phase is counted as phase-to-neutral.
- A server's supplies that have power share the load evenly. What it draws from
  the wall includes the supply's losses. If the powered supplies cannot deliver
  what it needs, it stops.
- Servers and switches draw their idle power unless a load test is running.

## Power connectors

The game has C13 outlets with C14 sockets, and C19 with C20. Common ratings are
10 A (IEC) or 15 A (UL) for C13, and 16 A or 20 A for C19
([McMaster-Carr](https://www.mcmaster.com/iec-320-connectors),
[Wikipedia: IEC 60320](https://en.wikipedia.org/wiki/IEC_320)). The game checks
that the plug fits, but not the current through one outlet. The feed from a
breaker to a strip stands for any suitable cable and connector; industrial plug
types are not modeled.

## Network cables

| Cable | Speed | Longest in the game |
|---|---|---|
| Cat6 | 1 Gb/s | 100 m |
| Cat6 | 10 Gb/s | 55 m |
| DAC | 10 Gb/s | 7 m |
| DAC | 25 or 100 Gb/s | 5 m |
| OM4 with SR modules | 10 Gb/s | 400 m (cables are sold up to 100 m) |
| OM4 with SR or SR4 modules | 25 or 100 Gb/s | 100 m |
| OS2 with LR or LR4 modules | 10 to 100 Gb/s | 10 km (cables are sold up to 100 m) |

- Cat6 at 10 Gb/s reaches 55 m in good conditions and about 37 m where cables
  crowd each other; the game always uses 55 m. 10G SR reaches 300 m on OM3 and
  400 m on OM4, and 25G SR 70 m and 100 m
  ([Intel](https://cdrdv2-public.intel.com/639302/ethernet%20cables%20and%20transceivers%20tech%20guide.pdf),
  [Cisco](https://www.cisco.com/c/en/us/products/collateral/interfaces-modules/transceiver-modules/datasheet-c78-736950.html)).
- Passive 25G DAC limits of 3 to 5 m are quoted, depending on the source. The
  100 Gb/s DAC length and the 100G LR4 distance have not been checked against a
  reference.
- Real 100G SR4 uses a multi-fiber connector and cable. The game uses the same
  multimode cable as for the other speeds.

## Complexity levels

These are game rules on top of the ones above.

- **Expert:** a circuit breaker, a panel's main breaker or a power strip that
  carries more than 80% of its rating for 6 game hours trips, in both regions.
  Time at or below 80% counts back down, one minute for one. A strip's rating
  is its own `amps`. Real equipment does not trip this way: it stands for the
  wear and heat that derating rules guard against.
- **Technician:** a tripped breaker recovers after 10 game minutes, with enough
  equipment switched off to stay within the rating. It comes back once it
  would fit flat out.

## Cable lengths

Cables come in stock lengths, and the shortest that fits is used.

- Within a rack: 45 mm for each unit between the two ends, plus 0.6 m.
- Between racks: 0.6 m for each tile of tray, plus 1.5 m at each end for an
  overhead tray or 1.0 m for an under-floor one, plus 0.5 m of slack.
