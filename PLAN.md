# Plan: `delegate` for macOS, Linux and Windows

The current `delegate` command cannot be ported as it is. It is a 4,687-line client, and the Mac app does the work: it owns the task store, runs the agents, makes the worktrees and applies accepts. A standalone tool needs its own engine. That engine is most of this project.

Status, December 29, 2026: Kunj started the build early. Steps 1 to 5 work on macOS, tested with a scripted agent and one real Claude Code task. ACP agents are not built. The test suite runs on Linux and Windows on every push. Counts are in PARITY.md.

0.2.0 adds projects, the window parts, waiting out usage limits, and releases with one-line installers. The parts are Delegate's answer to T3 Code. Left out: a file editor, a browser preview, tasks in the main checkout, and phone access.

Next: a signed-in Claude Code and Codex on Windows and Linux, and one real usage limit. Those have only been tested with a scripted agent.

The screen is a direct port of the Swift one, without a terminal library: rows are compared and only changed ones are sent. Ctrl+v belongs to Windows Terminal, so the review queue also opens with `/reviews` and from ctrl+f. Three details come from other tools: step verbs share a column (Hermes), replies and steps are marked `●` and `⎿` (Claude Code), and edits show their size (Codex).

Different from the design below: modules are single files under `src/`, not folders. `allow`, `deny`, `settings` and `shutdown` are new commands, because there is no app to answer or set things in. Undo also works on git tasks, which the Mac command sends to the app. A folder without git is copied, and accepting writes the reviewed files back. Claude Code on Linux is limited with Landlock and told to keep its settings in `~/.claude` (`CLAUDE_CONFIG_DIR`), which must be checked with a signed-in Claude Code there.

Spec source: `~/Delegate-release-next` at `28a8871e62629a376f86d9153ec74c34ecd16199` (0.8.0 in progress). Read it with `git show <sha>:<path>` so later edits there do not move the target. Move the pin on purpose, in its own commit, and update PARITY.md with it.

## Goal

One binary named `delegate` that does everything in [PARITY.md](PARITY.md) on all three systems, with no Mac app and no other runtime. It needs `git` and at least one of Claude Code or Codex, installed and signed in.

Not in scope: rooms, canvas, workflows, calendar, phone control, team sharing between people, earned trust. They are app features, not command line features.

## Decisions

| Decision | Choice | Why | Cost |
|---|---|---|---|
| Language | Rust (confirmed by Kunj, December 29) | One static binary per system, good process and terminal libraries | The Swift engine is reimplemented, not shared. Two engines must keep the same accept rules. |
| Rejected | Swift on all three | Would reuse 23,783 lines of DelegateCore, but 38 of its files import Darwin, the process layer uses `proc_pidinfo` and `posix_spawn`, and the task engine lives in the app on SwiftData | |
| Shape | One binary, two roles: client, and a background daemon it starts itself | Tasks must continue after the terminal closes | Daemon upgrades and crashes need handling |
| Store | SQLite, in this tool's own data folder | Works everywhere, safe with several terminals open | |
| Mac app's tasks | Separate. Never open the app's store | Two writers on one store would corrupt decisions | On a Mac, the two show different tasks |
| Protocol | Same requests and replies as control protocol v2 | The Swift tests become the spec, and this client could talk to the Mac app later | Must match Swift's JSON shape for enums and dates. Check with captured samples from a test host, never the live app |
| Install name | `delegate`, but built and run from `target/` until Kunj says install | `~/.local/bin/delegate` already points at the Mac app's tool | |

## Structure

```
src/
  cli/        arguments, output, exit codes, JSON
  tui/        screens, keys, themes, slash commands
  protocol/   requests, replies, framing (one JSON message per line, 6 MiB limit)
  daemon/     queue, slots, approvals, sharing question, restart recovery
  store/      SQLite schema and migrations
  agents/     claude, codex, acp: detection, launch arguments, stream parsing
  runner/     one supervised process per turn, output to files
  git/        worktrees, review, accept, snapshots, undo
  platform/   everything that differs by system; nothing else may use cfg(target_os)
```

### Platform module

| Need | macOS | Linux | Windows |
|---|---|---|---|
| Client to daemon | Unix socket, 0600, peer user check | Same | Named pipe limited to the current user |
| Stop an agent and its children | Process group | Process group | Job Object |
| Survive terminal close | New session | New session | Detached process, own job |
| Is it still the same process? | pid and start time | pid and start time | pid and creation time |
| Data folder | `~/Library/Application Support/delegate-cli` | `$XDG_STATE_HOME/delegate` | `%LOCALAPPDATA%\delegate` |
| Find agents | PATH and usual install folders | Same | Also `.exe` and npm `.cmd` files |

Prompts always go through stdin. On Windows this also avoids `cmd.exe` quoting and argument length limits.

### Keeping an agent inside its folder

This is the feature most likely to be weaker off the Mac. Today Claude Code runs inside `sandbox-exec`; Codex uses its own sandbox.

| | macOS | Linux | Windows |
|---|---|---|---|
| Codex | Its own sandbox | Its own sandbox, checked at startup | Its own sandbox if the installed version has one, checked at startup |
| Claude Code | `sandbox-exec`, same profile | Landlock or bubblewrap, chosen by the spike below | No equivalent planned |

Rule: the tool shows what is really enforced. If a limit cannot be enforced, the first-run question says so and the task waits for a yes. It never claims "Can edit the task workspace" when nothing stops a write elsewhere.

**Spike before Linux work:** Claude Code rewrites `~/.claude.json` in the home folder. Landlock grants access by folder and bubblewrap by mount, so replacing one file in a folder that is otherwise closed may fail in both. Test this first. If neither works, Linux gets the same honest warning as Windows.

## Rules that must not bend

1. Accept commits exactly the reviewed files. Each file must still match its reviewed hash, and the resulting tree must equal the accepted tree.
2. Accept needs the token of the review that was shown. A changed file, plan or effect makes the token invalid.
3. Creating a task twice with the same request ID makes one task.
4. A daemon restart never runs a turn twice. If it is unclear whether a turn ran, the task asks the person.
5. An agent started by Delegate can read the board but cannot create, answer, accept or stop tasks.
6. Undo puts back only what accept or the run changed, and refuses when the files have moved on.
7. Files that look like secrets are never copied into git objects by a snapshot.
8. Defaults match the app: accept does not commit, access is limited to the task workspace.

Port the tests for these first: `GitCommitReviewedTests`, `RunSnapshotTests`, `StagedUndoPreviewTests`, `GitWorktreeLockTests`, `RunnerPreparationTests`, `RunnerRecoveryAssessmentTests`, `ControlSocketTests`, `ControlServerTests`, `TerminalTests`.

## Build order

Each step ends with passing tests and a commit. Do not start the next one before that.

| Step | Result | Done when |
|---|---|---|
| 0. Skeleton | Cargo project, scripted fake agent, protocol types, spike results | Swift JSON samples decode; Landlock and bubblewrap answer written down |
| 1. Run | `run`, `ls`, `show`, `logs -f`, `send`, `stop`, `agents` | A fake task survives closing the client and killing the daemon |
| 2. Accept | Worktrees, `diff`, `accept`, `undo`, folders without git | All ported accept and undo tests pass, including stale tokens and commit hooks |
| 3. The rest | `check`, `switch`, `fresh`, `attach`, `remember`, `usage`, plans, questions, approvals, `install` | Every command and exit code row in PARITY.md is done |
| 4. Terminal screen | Board, task page, review queue, keys, themes | Every key row is done, tested by rendering to a buffer |
| 5. Slash commands | All groups in PARITY.md | A test fails if a name from the pinned catalog is unknown |
| 6. Three systems | CI on macOS, Linux, Windows; packages | Full suite passes on real runners for all three |
| 7. GitHub on accept | Push, open a pull request, merge, comment, close | Off by default; tested only against a throwaway repository Kunj approves |

Steps 1 to 5 must keep compiling for Linux and Windows, so platform problems do not pile up at step 6.

## Repository

Private: https://github.com/rathodkunj2005/delegate-cli (approved by Kunj, December 29). CI on Linux and Windows runs there. Set it up in step 0 with a build and the tests, so platform problems show early.

## Testing

- Use the scripted fake agent for everything. It replays saved stream output, asks questions, fails, hangs and leaves child processes behind.
- Use invented fixtures only. No real task titles, prompts or transcripts.
- One cargo command at a time, headless, in temporary folders. No test opens a window or touches the live Delegate store or socket.
- One small real Claude Code task in a throwaway repository after step 2. Codex only when Kunj allows it again and its spend cap is raised.
- "Compiles for Windows" is not "works on Windows". Say which one is true.

## Open questions

The defaults apply if nobody answers. None of them blocks steps 0 to 5.

1. **Should the Mac version also show the Mac app's tasks?** Default: no.
2. **Windows without a Claude Code sandbox: warn, or refuse limited access?** Default: warn and wait for a yes.
3. **What does `delegate open` do without an app?** Default: open the task in the terminal screen.
4. **Own computer for a task (Linux container)?** The app's create request has it, but no command line option does. Default: leave it out.

## Working rules

1. Read this file, PARITY.md and the newest Delegate handoff in Notion.
2. Check the pinned commit. If 0.8.0 has shipped, compare the CLI files, move the pin and update PARITY.md.
3. Check the Claude weekly limit before starting, and work in one session without parallel agents.
4. Do step 0, then continue in order. Update PARITY.md in the same commit as each feature.
5. Do not make the repository public, publish a package, install, or replace `~/.local/bin/delegate` without Kunj's word. Pushing build work to the private repository is approved (December 29).

The assumption this plan rests on: Claude Code and Codex accept the same launch flags and print the same stream on all three systems. Step 0 should check that against their documentation, and step 6 against the real programs.
