# Working on OpenDC

OpenDC is a data center building and hosting game in Rust, for Linux x86-64,
macOS arm64 and Windows x86-64. It can be modded.

**This repository is public.** Nothing personal goes into it: no names, email
addresses, paths on someone's computer, credentials or private notes. Private
notes belong in Claude's memory, outside the repository.

## Where things are

- `docs/DESIGN.md`: decisions and the answers behind them. The work in hand is
  under "The rest of M2".
- `docs/ROADMAP.md`: milestones. Others: `ELECTRICAL.md`, `MODDING.md`,
  `MUSIC.md` (credits).
- `crates/`: `opendc` (the game and interface windows), `opendc-sim`,
  `opendc-data`, `opendc-render`, `opendc-ui`, `opendc-script`, `opendc-audio`.
  `tools/spritegen` draws the base art. `tools/dev` holds the helper scripts.
- `mods/base`: the game's data and text. `web/`: the website.

## How we work

- Ask the owner design questions before each new stage of work. They welcome
  many. Record their answers, and your own choices marked as such, in
  `docs/DESIGN.md`.
- Report faithfully. Say what was tested and how, and what was not. Only people
  can judge feel on real hardware, and you cannot hear the audio.
- Keep the README, the docs and the website (`web/site/index.html` and its
  screenshots) true when features change.

## Code rules

- `opendc-sim` is deterministic: no floating point. All changes to a game go
  through a `Command`. `unsafe` code is forbidden.
- Text in the interface comes only from `mods/base/lang/en.toml`. A duplicate
  key stops it loading. Each `{}` is filled in order. Interface tests can check
  `strings.take_missing()` for missing keys.
- **Old saves must keep loading.** When the saved layout changes, follow the
  rules at the top of `crates/opendc-sim/src/save/mod.rs`: raise
  `SAVE_VERSION` and add `N.sav` and `N.expect` to
  `crates/opendc-sim/tests/saves` (the encoded save, and the game as named
  MessagePack). Tell the owner about any incompatibility before pushing it.
- `GOLDEN_HASH` in `crates/opendc-sim/tests/simulation.rs` changes only with an
  intended change to the simulation or its state.
- Bump the version in `Cargo.toml` when starting a new feature version.

## Check

```sh
bash tools/dev/check.sh
```

It formats the code (so it can change files), runs clippy with warnings as
errors, and tests the workspace. **No output means everything passed**, and the
exit status is 0. Any failure, including a timeout, prints a `FAILED:` line. It
can take several minutes. Give the command that runs it a long time limit. Do
not pipe it into something that hides the exit status.

Further checks, as the change calls for them:

```sh
cargo build -q --release --locked -p opendc
target/release/opendc --check-mods
timeout 100 xvfb-run -a target/release/opendc --exit-after 5   # audio device errors are expected without sound
cargo deny check
target/release/opendc --headless --start base:start/starter_room --size 640x360 \
    --open drives --screenshot shot.png   # then look at the picture
```

Screenshots also take `--commands docs/examples/racks.toml`,
`--commands docs/examples/business.toml`, `--advance 2000` and
`--design base:server_design/web`. `--help` lists every option.

## Commit and push

```sh
bash tools/dev/commit.sh "OpenDC 0.3.0: what changed

Notes for players."
```

It stages **everything**, scans what is new, commits and pushes, so look at
`git status` first. It needs `.git/info/private-patterns` (see the top of the
script). Put any attribution lines your session asks for in `COMMIT_TRAILERS`.
Read the scan hits; never weaken or get around the scan to make a commit pass.

**A push to `main` that passes CI publishes a public test build and the
website.** The game shows the head commit message as that build's release notes,
so write it for players. CI keeps the 10 newest test builds. To push without
any of that, put `[skip ci]` in the message. Mentioning that marker anywhere in
a message has the same effect.

## Watch CI

Find the run **for the commit you pushed**, not just the newest one, then watch
it. It takes about 10 to 20 minutes, so run this in the background:

```sh
sha=$(git rev-parse HEAD)
gh run list --branch main --limit 5 --json databaseId,headSha \
    --jq ".[] | select(.headSha==\"$sha\") | .databaseId"
gh run watch <id> --exit-status --interval 60
gh run view <id> --json conclusion,jobs
gh release list --limit 2
```

The run can take a little while to appear. A new push cancels a run still in
progress. The job "Website and browser demo" builds the website from `main` and
the demo from an older release: its passing does not mean the demo was updated.

## Browser demo

The demo **stays on the 0.2.0 release** (Milestone 1), built from `DEMO_TAG` in
`.github/workflows/ci.yml` by that tag's own `web/build.sh`. Do not move it
unless the owner asks. CI no longer builds or lints newer code for the browser,
and there is no need to do so locally. The browser code is still in the source,
unchecked, so moving the demo to a newer release may need fixes first.

## Releases and safety

- **Make a stable release (a `v*` tag) only when the owner asks.** Patch
  versions go out as test builds only; stable releases are `x.y.0`.
- **Scan for private information before every push.** `commit.sh` does, but it
  only knows its patterns: read the diff too.
- **Never write a password down:** not in a file, the repository, memory, a
  script, a command or a message. If something needs administrator rights, ask
  the owner.
- Ask before other actions that publish something or are hard to undo.
