<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/banner-dark.svg">
    <img src="assets/banner-light.svg" alt="delegate: hand work to Claude Code and Codex from the terminal" width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/rathodkunj2005/delegate-cli/actions/workflows/test.yml"><img src="https://img.shields.io/github/actions/workflow/status/rathodkunj2005/delegate-cli/test.yml?branch=main&amp;label=tests&amp;style=flat-square" alt="tests"></a>
  <a href="https://github.com/rathodkunj2005/delegate-cli/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/rathodkunj2005/delegate-cli/release.yml?label=build&amp;style=flat-square" alt="build"></a>
  <a href="https://github.com/rathodkunj2005/delegate-cli/releases/latest"><img src="https://img.shields.io/github/v/release/rathodkunj2005/delegate-cli?style=flat-square&amp;color=e0603f" alt="latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/rathodkunj2005/delegate-cli?style=flat-square&amp;color=e0603f" alt="MIT license"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/rust-1.89%2B-e0603f?style=flat-square&amp;logo=rust&amp;logoColor=white" alt="Rust 1.89+"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-e0603f?style=flat-square" alt="macOS, Linux, Windows">
</p>

**Hand work to Claude Code and Codex from the terminal, and keep going after the terminal closes.** `delegate` is one Rust program: a full-screen board, a command line and a background service that keeps tasks running after the window is gone. No Mac app is needed. Tasks work in their own copies of your projects, wait out usage limits, and stop for your review with the diff in front of you.

[Install](#install) · [Quick start](#quick-start) · [The screen](#the-screen) · [Commands](#commands) · [Slash commands](#slash-commands) · [Settings](#settings) · [How tasks run](#how-tasks-run) · [Development](#development)

## Install

It needs `git`, and Claude Code or Codex signed in.

**macOS and Linux**

```sh
curl -fsSL https://raw.githubusercontent.com/rathodkunj2005/delegate-cli/main/install.sh | sh
```

**Windows** (PowerShell)

```powershell
irm https://raw.githubusercontent.com/rathodkunj2005/delegate-cli/main/install.ps1 | iex
```

Then run `delegate`. The script downloads the build for your system, checks it against `SHA256SUMS`, and installs it in `~/.local/bin` on macOS and Linux. On Windows it installs to `%LOCALAPPDATA%\Programs\delegate` and adds that folder to your user `PATH`. It needs no `sudo`, and the same line updates in place.

If the install folder already has a `delegate` symlink, as the Mac app's command does in `~/.local/bin`, that link stays and this program is installed as `delegate-cli`. Hints and errors use whichever name was installed.

The programs are not signed. A file downloaded by hand from [Releases](https://github.com/rathodkunj2005/delegate-cli/releases) gets a warning from macOS or Windows; the lines above do not.

| Variable | What it changes |
|---|---|
| `DELEGATE_BIN` | Install folder. Default `~/.local/bin`, or `%LOCALAPPDATA%\Programs\delegate` on Windows |
| `DELEGATE_VERSION` | A tag to install instead of the newest, such as `v0.2.2` |
| `DELEGATE_FROM` | A folder that already holds the release files and `SHA256SUMS` |
| `DELEGATE_HOME` | Where tasks, transcripts and the service live. Default `~/Library/Application Support/delegate-cli` on macOS, `$XDG_STATE_HOME/delegate` (usually `~/.local/state/delegate`) on Linux, `%LOCALAPPDATA%\delegate` on Windows |

The same [Releases](https://github.com/rathodkunj2005/delegate-cli/releases) page has the archives on their own: `delegate-macos-arm64.tar.gz`, `delegate-macos-x64.tar.gz`, `delegate-linux-x64.tar.gz`, `delegate-linux-arm64.tar.gz` and `delegate-windows-x64.zip`.

## Quick start

```sh
delegate                              # open the full screen in this folder
delegate "fix the failing tests"      # open it with a task already started
delegate run "add rate limiting" -a codex --detach
delegate ls --all --json              # script the board
delegate help                         # every command
```

Bare `delegate` draws the full screen. In a pipe, commands print plain text or JSON instead: JSON alone on stdout, waiting reasons on stderr, so `delegate show <task> --json | jq` stays valid. Exit codes are `0` done or ready for review, `1` failed or interrupted, `2` needs you or declined, and `64` wrong usage or missing confirmation.

## The screen

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screen-dark.svg">
  <img src="assets/screen-light.svg" alt="The delegate window: projects on the left, the open task and its transcript in the middle, and its live changes as a diff on the right" width="100%">
</picture>

The project list is on the left, the open task and its transcript in the middle, and what the task changed on the right. Leaving the window, or closing the terminal, changes nothing; the next visit starts with a count of what happened since.

| Key | What it does |
|---|---|
| `ctrl+b` | Projects and their tasks, on the left |
| `ctrl+l` | What the open task changed, live, on the right |
| `ctrl+t` | A terminal in the task's folder, at the bottom |
| `ctrl+v` | Review queue across projects |
| `ctrl+f` | Jump to a task, project or action |
| `ctrl+y` | Next task that needs you; your draft stays |
| `shift+tab` | Plan first: approve a plan before any edits |
| `tab` | Switch agent for new tasks |
| `/` | Slash commands |
| `@` | Name a file in this project |
| `!` | Run a command in your own shell |
| `?` | Every key |
| `ctrl+c` | Clear, then leave; agents keep working |

`?` shows all 23 keys, and `/keys` opens the same list. Eleven themes, eight accent colors and the rest of the terminal preferences are under `/theme`, `/color` and `/config`.

## Commands

### Tasks

| Command | What it does |
|---|---|
| `delegate` | Open the full screen |
| `delegate "fix the tests"` | Open it and start a task in this folder |
| `delegate run "…"` | Start a task and print its output here; `run -` reads the prompt from stdin, up to 262,144 bytes |
| `delegate open [task]` | Open the full screen on a task |
| `delegate ls` | Tasks in this folder; `--all` for everywhere |
| `delegate show <task>` | Status, questions and result |
| `delegate logs <task>` | Transcript; `-f` follows it |
| `delegate send <task> "…"` | Reply, answer or ask for changes |
| `delegate start <task>` | Start or retry |
| `delegate stop <task>` | Stop the agent |
| `delegate archive <task>` | Archive |
| `delegate allow <task>` / `delegate deny <task>` | Answer yes or no to what a task is waiting for |
| `delegate remember "…"` | Tell every later task in this project |

`allow` and `deny` answer an access approval or a sharing question. A question from the agent itself is answered with `delegate send <task> "…"`, or with a number key in the window.

### Review and handoff

| Command | What it does |
|---|---|
| `delegate diff <task>` | What changed; `--now` also works while the agent is still working |
| `delegate accept <task>` | Review, confirm and accept; also approves a plan |
| `delegate undo <task>` | Put back what the task changed |
| `delegate commit <task> [message]` | Commit an accepted change on the task's branch |
| `delegate check <task> -a codex` | Another agent judges the change |
| `delegate switch <task> codex ["note"]` | Continue with another agent, with an optional note |
| `delegate fresh <task> ["note"]` | Continue in a new session, with an optional note |
| `delegate attach <task> <file>…` | Give the agent files |

### Projects, agents and service

| Command | What it does |
|---|---|
| `delegate projects` | Every project, with what waits in it |
| `delegate project new <name> [folder]` | Add a project; the folder is optional |
| `delegate project instructions <name> ["…"]` | Show or set what every agent there is told; `-` reads stdin |
| `delegate project rename <name> <new name>` | Also `folder <name> <path>` and `remove <name>` |
| `delegate project move <task> <name>` | Put a task in another project, or `none` for no project |
| `delegate agents` | Which agents are ready |
| `delegate usage` | How much of each limit is used |
| `delegate settings [name] [value]` | See or change settings |
| `delegate install` | Put `delegate` on your PATH |
| `delegate shutdown` | Close the background service; agents keep working |
| `delegate help` / `delegate version` | Every command; the version, without connecting |

### Options

| Option | What it does |
|---|---|
| `-a, --agent` | Choose the agent: `claude` or `codex` |
| `-m, --model <name>` | Model for a new task |
| `--plan` | Plan before editing; nothing is edited until you approve the plan |
| `-p, --project <name>` | Work in that project instead of this folder |
| `-d, --detach` | Return after creating the task (`run`) |
| `--json` | JSON on stdout (`ls`, `show`, `run`, `projects`, `diff`, `agents`, `usage`) |
| `--request-id <uuid>` | Same ID, same task, so a retry never runs twice |
| `-f, --follow` | Follow the transcript (`logs`) |
| `--all` | Every project (`ls`) |
| `--now` | Show changes while the agent is still working (`diff`) |
| `-y, --yes` | Skip the confirmation for `accept`, `undo` or `project remove`; with `accept`, pair with `--review-token` |
| `--review-token <token>` | Accept exactly the review or plan you read; only valid with `--yes` |
| `--force` | Replace an existing link (`install`) |

`--` ends the options, so a prompt that starts with a dash still works.

## Slash commands

Inside the window, `/` lists 71 slash commands and `?` lists the 23 keys; `/help` shows the full table there. The commands fall into six groups:

- **Start work**: `/new`, `/batch` (one task per line), `/both` (one task to both agents, compared), `/plan` (propose first, then approve), `/goal`.
- **Steer a task**: `/next`, `/start`, `/stop`, `/switch`, `/fresh`, `/compact`, `/fork`, `/btw`, `/loop`, `/attach`, `/rename`, `/archive`, `/delete`.
- **Review and finish**: `/reviews`, `/diff`, `/check`, `/accept`, `/undo`, `/commit`, `/push`, `/pr`, `/recap`, `/copy`, `/export`.
- **Agents and limits**: `/agent`, `/model`, `/effort`, `/permissions`, `/usage`, `/status`, `/terminal`, `/claude`, `/codex`.
- **Project knowledge**: `/projects`, `/project`, `/move`, `/remember`, `/memory`, `/skills`, `/reload`, `/cd`, `/pwd`.
- **This terminal**: `/sidebar`, `/changes`, `/shell`, `/tasks`, `/find`, `/all`, `/theme`, `/color`, `/config`, `/vim`, `/history`, `/doctor`, `/keys`, `/quit`.

`/pr` pushes the task's branch and opens a pull request with `gh`; pushing always shows where it goes and asks first. `/both` gives the same task to each agent and compares the results, using each one's limit. `/skills` and your own commands in `.delegate/commands`, `.claude/commands` and `~/.codex/prompts` work with every agent.

There are 44 aliases (`/settings` for `/config`, `/handoff` for `/switch`, `/cost` for `/usage`, `/ship` for `/accept`). The 14 commands Claude Code and Codex document that have nothing to act on here, such as `/worktree` and `/schedule`, say why in one line. The full catalog is in [`src/tui/catalog.rs`](src/tui/catalog.rs).

## Settings

| Setting | Values | Default | What it does |
|---|---|---|---|
| `access` | `readOnly`, `scoped`, `systemWide` | `scoped` | What agents may write to: read only, the task workspace, or the whole computer |
| `slots` | 1–16 | 3 | How many agents work at once |
| `commit` | `on`, `off` | `off` | Accepting a change commits it on the task's branch |
| `limit` | `wait`, `switch`, `ask` | `wait` | When an agent's usage limit is reached: wait for the reset, hand the task to the other agent, or stop and ask |
| `claude.model` | model name | agent default | Model for Claude Code |
| `codex.model` | model name | agent default | Model for Codex |
| `claude.path` | path | `PATH` | Where Claude Code is when it is not on `PATH` |
| `codex.path` | path | `PATH` | Where Codex is when it is not on `PATH` |
| `share` | `on`, `off` | asks once per project | Let agents in the same project see each other's progress |

```sh
delegate settings                    # every setting and its value
delegate settings limit switch       # on a usage limit, use the other agent
delegate settings commit on          # commit when you accept
delegate settings access readOnly    # agents may read, not write
```

## How tasks run

**Each task gets its own copy.** In a git project, every task works in its own worktree on a branch under `delegate/`, starting from your last commit; uncommitted changes stay out. Folders outside git get a copied workspace. Accepting marks the task done and does not commit, merge or push: `delegate settings commit on` (or `delegate commit <task>`) commits the accepted change on the task branch, and `/push` and `/pr` publish it. In a folder without git, accepting writes the changed files back to the folder. `delegate undo <task>` restores the project's files for a folder outside git, adds a commit on the task branch that reverses an accepted one, or restores the task's uncommitted files and keeps the agent's version as `refs/delegate/…`.

**Accept is exact.** `delegate accept <task>` prints the diff, the warnings and every effect of accepting, then asks. If the files or the effects changed since that review, it refuses. For scripts, `delegate diff <task> --json` returns a review token, and `delegate accept <task> --yes --review-token <token>` accepts the change you read and nothing else. A ready plan uses the `planToken` from `delegate show <task> --json` in the same way; a plan is always written read-only.

**Access is asked once, per agent and level.** The first task for an agent at an access level asks what it may write to, and lists what the system does not enforce. The answer is remembered for that agent and level; `delegate settings access` sets the default. Plans are always `readOnly`.

**Limits and questions wait.** When an agent's usage limit is reached, the task waits by default and continues by itself after the reset. `delegate settings limit switch` hands the task to the other agent instead; `ask` stops and waits for you. A task that needs an answer, an approval or a sharing decision stops the same way. `delegate allow <task>` and `delegate deny <task>` answer approvals and sharing questions; questions from the agent are answered with `delegate send`, or with a number key in the window. A second agent working in a project asks once whether agents there may see each other's progress; access stays the same.

**The service stays up.** The background service starts on first use. Closing the terminal or choosing `/quit` leaves agents working, and `delegate shutdown` closes the service while running agents keep going; the next command starts it again. On an M-series Mac, `delegate ls` takes about 3 ms, start to finish (median of 30 runs, release build).

## Development

Rust 1.89 or newer, edition 2024.

```sh
cargo build --release          # target/release/delegate
```

Tests use a scripted agent and no model:

```sh
cargo build --locked --examples
cargo test --locked -- --test-threads=2
```

[`.github/workflows/test.yml`](.github/workflows/test.yml) runs those on Ubuntu and Windows, builds the release binary, and times it with the `speed` example. The [release workflow](.github/workflows/release.yml) builds macOS arm64 and x64, Linux x64 and arm64, and Windows x64 from a version tag and publishes them with `SHA256SUMS`.

[PARITY.md](PARITY.md) compares this program with the Mac app's `delegate` command: 254 rows, 242 done, 9 partial (written, but no test of its own), 3 changed on purpose because there is no app, 0 left. Counted on macOS with a scripted agent; real Claude Code has run once and Codex never.

## Open question

Whether Claude Code can be kept inside its folder on Windows. Until then, the tool says that nothing limits it there, and asks first.

[MIT license](LICENSE)
