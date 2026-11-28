-- An example of what a script can do. See docs/MODDING.md.
--
-- `game` holds facts about the game. `state` is kept in the save, and is the
-- only thing that lasts from one call to the next. `opendc` is what a script
-- can ask the game to do.

local GRANT = 150
local CLIENTS_FOR_GRANT = 3
local KNOWN_AT = 50

function on_start(game, state)
    state.grants = 0
    opendc.message("Welcome from the town. Find " .. CLIENTS_FOR_GRANT
        .. " clients and ask us about a grant.")
end

function on_day(game, state)
    -- A grant on the first of each month, for a firm that is trading.
    if game.day == 1 and game.clients >= CLIENTS_FOR_GRANT then
        opendc.add_money(GRANT)
        state.grants += 1
        opendc.message("The town has paid its monthly grant.")
    end

    -- A present, once, when people have heard of the company.
    if not state.thanked and game.reputation >= KNOWN_AT then
        state.thanked = true
        opendc.give_part("base:drive/hdd_sata_4t", 2)
        opendc.message("A neighbor has left two spare drives in your store.")
    end

    -- Now and then, a batch job from the fair's organizers.
    if game.reputation >= KNOWN_AT and opendc.random(30) == 1 then
        opendc.post_job("base:contract/render")
        opendc.message("There is a new job on the board.")
    end
end
