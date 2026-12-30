# delegate

Hands work to Claude Code and Codex from the terminal, and keeps it going after the terminal closes. One Rust program, no Mac app needed.

## Install

It needs `git`, and Claude Code or Codex signed in. This repository is private, so the download needs [GitHub's `gh`](https://cli.github.com) signed in to an account that can see it (`gh auth login`).

**macOS and Linux**

```sh
gh api repos/rathodkunj2005/delegate-cli/contents/install.sh -H "Accept: application/vnd.github.raw" | sh
```

**Windows** (PowerShell)

```powershell
gh api repos/rathodkunj2005/delegate-cli/contents/install.ps1 -H "Accept: application/vnd.github.raw" | Out-String | iex
```

Then run `delegate`. If the Mac app's own `delegate` is already there, it stays, and this one is called `delegate-cli`. The same line updates. The programs are not signed: a file downloaded by hand from [Releases](https://github.com/rathodkunj2005/delegate-cli/releases) gets a warning from macOS or Windows, the lines above do not.

## Use

Bare `delegate` opens the full screen: tasks by what they need, a message box, and 71 slash commands (`/` lists them, `?` shows the keys). In a pipe, every command prints plain text or JSON instead. [PARITY.md](PARITY.md) compares it with the Mac app's command: 242 of 254 rows done, 9 written but not fully tested, 3 changed because there is no app.

| Key | Part of the window |
|---|---|
| ctrl+b | Projects and their tasks, on the left |
| ctrl+l | What the open task changed, live, on the right |
| ctrl+t | A terminal in the task's folder, at the bottom |

When an agent's usage limit runs out, its task waits and continues by itself after the reset. `delegate settings limit switch` hands it to the other agent instead, `ask` stops.

On an M-series Mac the first screen is drawn 13 ms after launch and a key shows up in 0.3 ms (medians of 15 runs, release build).

```sh
delegate
delegate "fix the tests"
delegate help
```

Each task works in its own copy of the project. Accepting does not commit unless you run `delegate settings commit on`.

From source: `cargo build --release`. Tests use a scripted agent and no model:

```sh
cargo build --examples && cargo test -- --test-threads=2
```

Open question: whether Claude Code can be kept inside its folder on Windows. Until then the tool says that nothing limits it there, and asks first.
