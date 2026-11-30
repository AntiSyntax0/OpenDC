//! The sandbox that mods' Luau scripts run in.
//!
//! A script sees a few facts about the game and a small table of things it may
//! ask for. What it asks for reaches the game as ordinary commands. It has no
//! files, network, programs or clock, and each call is limited in time and
//! memory.
//!
//! Each call runs in a fresh interpreter. Only the `state` table passes from
//! one call to the next, and it is kept in the game, so a loaded save carries
//! on just as the game it was saved from would have.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use mlua::chunk::ChunkMode;
use mlua::{Lua, LuaSerdeExt, Table, Value, Variadic, VmState};
use opendc_data::{Id, ModScripts, Registry, fnv1a64};
use opendc_sim::{
    Command, CommandError, GameState, MOST_SCRIPT_GOODS, MOST_SCRIPT_MONEY, MOST_SCRIPT_STATE,
    Money, Rng, ScriptAction, TICKS_PER_DAY,
};

/// The most memory one call may use.
const MOST_MEMORY: usize = 16 * 1024 * 1024;
/// How many times the interpreter may check in during one call. It does so at
/// every turn of a loop and every call, so this bounds the work done in the
/// same way on every computer.
const MOST_CHECKS: u32 = 200_000;
/// A backstop for work the checks do not see, inside one library call. No
/// honest script comes near it.
const MOST_TIME: Duration = Duration::from_secs(1);
const MOST_ACTIONS: usize = 16;
const MOST_MESSAGES: usize = 3;
const MOST_MESSAGE_CHARS: usize = 200;
const MINUTES_AN_HOUR: u64 = 60;

/// What a script has to say to the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Message {
        from: String,
        text: String,
    },
    /// A script went wrong, and its mod's scripts are off until another game
    /// is begun or loaded.
    Failed {
        from: String,
        why: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hook {
    /// Once in each game, the first time the mod is in it.
    Start,
    Hour,
    Day,
}

impl Hook {
    fn function(self) -> &'static str {
        match self {
            Self::Start => "on_start",
            Self::Hour => "on_hour",
            Self::Day => "on_day",
        }
    }
}

#[derive(Clone)]
struct Module {
    scripts: ModScripts,
    failed: bool,
}

/// What one call asked for.
#[derive(Default)]
struct Asked {
    actions: Vec<ScriptAction>,
    messages: Vec<String>,
}

struct Outcome {
    asked: Asked,
    state: String,
}

#[derive(Clone, Default)]
pub struct Scripts {
    modules: Vec<Module>,
}

/// Text from a mod, fit to show: one line, not too long.
fn tidy(text: &str, most: usize) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(most)
        .collect()
}

fn refused(why: impl Into<String>) -> mlua::Error {
    mlua::Error::runtime(why.into())
}

fn content_id(text: &str) -> mlua::Result<Id> {
    text.parse()
        .map_err(|_| refused(format!("'{}' is not an ID", tidy(text, 60))))
}

fn how_many(count: Option<i64>) -> mlua::Result<u16> {
    let count = count.unwrap_or(1);
    u16::try_from(count)
        .ok()
        .filter(|c| (1..=MOST_SCRIPT_GOODS).contains(c))
        .ok_or_else(|| refused(format!("a count must be 1 to {MOST_SCRIPT_GOODS}")))
}

/// The `opendc` table of things a script may ask for.
fn requests(lua: &Lua, asked: &Rc<RefCell<Asked>>, rng: Rng) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let act = |asked: &RefCell<Asked>, action: ScriptAction| {
        let mut asked = asked.borrow_mut();
        if asked.actions.len() >= MOST_ACTIONS {
            return Err(refused("asked for too much at once"));
        }
        asked.actions.push(action);
        Ok(())
    };

    let out = Rc::clone(asked);
    table.set(
        "message",
        lua.create_function(move |_, text: String| {
            let mut asked = out.borrow_mut();
            if asked.messages.len() >= MOST_MESSAGES {
                return Err(refused("sent too many messages at once"));
            }
            asked.messages.push(tidy(&text, MOST_MESSAGE_CHARS));
            Ok(())
        })?,
    )?;
    let out = Rc::clone(asked);
    table.set(
        "add_money",
        lua.create_function(move |_, units: f64| {
            if !units.is_finite() || units.abs() > MOST_SCRIPT_MONEY as f64 {
                return Err(refused("that is not an amount of money"));
            }
            let amount = Money::from_cents((units * 100.0).round() as i64);
            act(&out, ScriptAction::Money { amount })
        })?,
    )?;
    let out = Rc::clone(asked);
    table.set(
        "give_part",
        lua.create_function(
            move |_, (part, count, length_m): (String, Option<i64>, Option<u16>)| {
                let action = ScriptAction::GiveParts {
                    part: content_id(&part)?,
                    length_m: length_m.unwrap_or(0),
                    count: how_many(count)?,
                };
                act(&out, action)
            },
        )?,
    )?;
    let out = Rc::clone(asked);
    table.set(
        "give_server",
        lua.create_function(move |_, (design, count): (String, Option<i64>)| {
            let action = ScriptAction::GiveServers {
                design: content_id(&design)?,
                count: how_many(count)?,
            };
            act(&out, action)
        })?,
    )?;
    let out = Rc::clone(asked);
    table.set(
        "post_job",
        lua.create_function(move |_, contract: String| {
            let action = ScriptAction::PostJob {
                contract: content_id(&contract)?,
            };
            act(&out, action)
        })?,
    )?;
    let rng = RefCell::new(rng);
    table.set(
        "random",
        lua.create_function(move |_, most: u32| {
            if most == 0 {
                return Err(refused("random(n) needs n of at least 1"));
            }
            Ok(rng.borrow_mut().below(most) + 1)
        })?,
    )?;
    Ok(table)
}

/// What a script is told about the game.
fn facts(lua: &Lua, game: &GameState) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let date = game.date();
    let company = game.company();
    let business = game.business();
    table.set("days", game.tick() / u64::from(TICKS_PER_DAY))?;
    table.set("year", date.year())?;
    table.set("month", date.month())?;
    table.set("day", date.day())?;
    table.set("hour", game.minute_of_day() / 60)?;
    table.set("company", company.name.as_str())?;
    table.set("cash", company.cash.cents() as f64 / 100.0)?;
    table.set("loan", company.loan.cents() as f64 / 100.0)?;
    table.set("reputation", business.reputation())?;
    table.set("clients", business.clients().count())?;
    table.set("contracts", business.contracts().count())?;
    table.set(
        "difficulty",
        format!("{:?}", game.difficulty()).to_lowercase(),
    )?;
    let name = |level: opendc_sim::Complexity| format!("{level:?}").to_lowercase();
    let levels = game.levels();
    table.set(
        "complexity",
        levels.overall().map_or_else(|| "mixed".to_owned(), name),
    )?;
    let areas = lua.create_table()?;
    for skill in opendc_sim::Skill::ALL {
        let key = format!("{skill:?}").to_lowercase();
        areas.set(key, name(levels.of(skill)))?;
    }
    table.set("levels", areas)?;
    Ok(table)
}

/// Takes away whatever would let two computers disagree, or reach outside.
fn strip(lua: &Lua) -> mlua::Result<()> {
    let globals = lua.globals();
    for name in [
        "os",
        "require",
        "loadstring",
        "getfenv",
        "setfenv",
        "newproxy",
        "collectgarbage",
        "gcinfo",
    ] {
        globals.set(name, Value::Nil)?;
    }
    let math: Table = globals.get("math")?;
    math.set("random", Value::Nil)?;
    math.set("randomseed", Value::Nil)?;
    Ok(())
}

/// Runs one hook of one mod, if it has it.
fn call(scripts: &ModScripts, hook: Hook, game: &GameState) -> mlua::Result<Outcome> {
    let lua = Lua::new();
    lua.set_memory_limit(MOST_MEMORY)?;
    let checks = Cell::new(0_u32);
    // Once over a limit it stays over, so catching the error does not help.
    let started = Instant::now();
    lua.set_interrupt(move |_| {
        checks.set(checks.get().saturating_add(1));
        if checks.get() > MOST_CHECKS || started.elapsed() > MOST_TIME {
            Err(refused("ran for too long"))
        } else {
            Ok(VmState::Continue)
        }
    });
    strip(&lua)?;
    let asked = Rc::new(RefCell::new(Asked::default()));
    let seed = fnv1a64(scripts.mod_id.as_bytes()) ^ game.tick();
    let table = requests(&lua, &asked, Rng::new(seed, hook as u64))?;
    lua.globals().set("opendc", table)?;
    let name = scripts.mod_id.clone();
    lua.globals().set(
        "print",
        lua.create_function(move |lua, values: Variadic<Value>| {
            let mut texts = Vec::new();
            for value in values {
                let tostring: mlua::Function = lua.globals().get("tostring")?;
                texts.push(tostring.call::<String>(value)?);
            }
            log::info!("{name}: {}", tidy(&texts.join(" "), 500));
            Ok(())
        })?,
    )?;
    lua.sandbox(true)?;

    for (path, text) in &scripts.files {
        lua.load(text.as_str())
            .set_name(format!("={}/{path}", scripts.mod_id))
            .set_mode(ChunkMode::Text)
            .exec()?;
    }

    let kept = game.script_state(&scripts.mod_id);
    let kept: serde_json::Value = kept
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_else(|| serde_json::Value::Object(Default::default()));
    let state = match lua.to_value(&kept)? {
        Value::Table(table) => table,
        _ => lua.create_table()?,
    };
    if let Value::Function(function) = lua.globals().get(hook.function())? {
        function.call::<()>((facts(&lua, game)?, state.clone()))?;
    }
    let state: serde_json::Value = lua
        .from_value(Value::Table(state))
        .map_err(|e| refused(format!("'state' holds something that cannot be kept: {e}")))?;
    let state = state.to_string();
    if state.len() > MOST_SCRIPT_STATE {
        return Err(refused("'state' holds too much"));
    }
    // The closures hold the other end of this until the interpreter goes.
    drop(lua);
    let asked = std::mem::take(&mut *asked.borrow_mut());
    Ok(Outcome { asked, state })
}

impl Scripts {
    pub fn new(scripts: &[ModScripts]) -> Self {
        let modules = scripts
            .iter()
            .map(|scripts| Module {
                scripts: scripts.clone(),
                failed: false,
            })
            .collect();
        Self { modules }
    }

    /// For a game that has just been begun or loaded. Turns failed scripts
    /// back on and starts the mods that are new to the game.
    pub fn begin(&mut self, registry: &Registry, game: &mut GameState) -> Vec<Said> {
        let mut said = Vec::new();
        for module in &mut self.modules {
            module.failed = false;
            if game.script_state(&module.scripts.mod_id).is_none() {
                run(module, Hook::Start, registry, game, &mut said);
            }
        }
        said
    }

    /// To be called after every tick of the simulation.
    pub fn after_tick(&mut self, registry: &Registry, game: &mut GameState) -> Vec<Said> {
        let mut said = Vec::new();
        if !game.tick().is_multiple_of(MINUTES_AN_HOUR) {
            return said;
        }
        let midnight = game.minute_of_day() == 0;
        for module in &mut self.modules {
            run(module, Hook::Hour, registry, game, &mut said);
            if midnight {
                run(module, Hook::Day, registry, game, &mut said);
            }
        }
        said
    }
}

fn run(
    module: &mut Module,
    hook: Hook,
    registry: &Registry,
    game: &mut GameState,
    said: &mut Vec<Said>,
) {
    if module.failed {
        return;
    }
    let from = module.scripts.mod_id.clone();
    let fail = |module: &mut Module, why: String, said: &mut Vec<Said>| {
        module.failed = true;
        let why = tidy(&why, 400);
        log::warn!("{from}: {}: {why}", hook.function());
        said.push(Said::Failed {
            from: module.scripts.mod_id.clone(),
            why,
        });
    };
    let outcome = match call(&module.scripts, hook, game) {
        Ok(outcome) => outcome,
        Err(error) => return fail(module, error.to_string(), said),
    };
    let from = &module.scripts.mod_id.clone();
    for text in outcome.asked.messages {
        said.push(Said::Message {
            from: from.clone(),
            text,
        });
    }
    let mut apply = |action: ScriptAction| {
        let command = Command::Script {
            module: from.clone(),
            action,
        };
        game.apply(registry, &command)
    };
    for action in outcome.asked.actions {
        match apply(action) {
            // A full job board is no fault of the script's.
            Ok(()) | Err(CommandError::NothingToDo) => {}
            Err(error) => {
                let why = format!("the game refused what it asked for: {error:?}");
                return fail(module, why, said);
            }
        }
    }
    let unchanged = game.script_state(from) == Some(outcome.state.as_str());
    if !unchanged {
        let remember = ScriptAction::Remember {
            state: outcome.state,
        };
        let command = Command::Script {
            module: from.clone(),
            action: remember,
        };
        if let Err(error) = game.apply(registry, &command) {
            fail(module, format!("could not keep its state: {error:?}"), said);
        }
    }
}
