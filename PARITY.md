# Parity with the Mac app's `delegate`

254 rows, 58 done and 15 partial, on macOS only. "Partial" is written but has no test of its own. "All features" may be claimed only when every row says done, or changed with Kunj's agreement.

Taken from the pinned commit `28a8871e62629a376f86d9153ec74c34ecd16199`. Status is `todo`, `partial`, `done` or `changed`. Mark a row done only with a test that would fail without it.

## Commands (24)

| Command | What it does | Status |
|---|---|---|
| delegate | Open the terminal screen in this folder | todo |
| delegate "…" | Start a task here and watch it | done |
| run "…" | Start and print progress; `run -` reads stdin up to 262,144 bytes; `--` ends options | done |
| ls, list | Tasks in this folder, `--all` for everywhere | done |
| show | Status, questions, result | done |
| logs | Transcript, `-f` follows | done |
| send | Reply, answer or ask for changes | done |
| diff | What changed | done |
| accept | Review, confirm, accept; also approves a plan | done |
| check | Another agent judges the change | done |
| switch | Continue with another agent, optional note | done |
| fresh | Continue in a new session, optional note | done |
| attach | Give the agent files | done |
| undo | Put back what accepting changed | done |
| start, retry | Start or retry | done |
| stop | Stop the agent | done |
| archive | Archive | done |
| remember | Save something for later tasks in this project | done |
| usage | How much of each limit is used | partial |
| open | **Changed:** opens the task in the terminal screen, because there is no app | todo |
| agents | Which agents are ready | done |
| install | Put `delegate` on PATH; must work on Windows too | done |
| help, --help, -h | Help | done |
| version, --version, -v | Version, without connecting | done |

## Options (12)

| Option | What it does | Status |
|---|---|---|
| -a, --agent | claude, codex; also ACP by its configured name | done |
| -m, --model | Model for a new task | partial |
| --plan | Plan before editing | done |
| --request-id | Same ID, same task | done |
| --json | ls, show, run, agents, diff, usage | partial |
| -d, --detach | Return after creation | done |
| -f, --follow | Follow logs | done |
| --all | Every project | done |
| -y, --yes | Confirm accept or undo | done |
| --review-token | Required with --yes for a diff; only valid with --yes | done |
| --force | Replace an install link | done |
| Wrong option for a command | Refused with exit 64 | done |

## Exit codes and output (6)

| Item | What it does | Status |
|---|---|---|
| 0 | Succeeded, including detached creation or a turn ready for review | done |
| 1 | Failed or interrupted | done |
| 2 | Needs a person, or the person declined | done |
| 64 | Wrong usage or missing confirmation | done |
| JSON shapes | Same fields as the pinned commit for every --json command | partial |
| stderr | Waiting reasons go there, so JSON on stdout stays valid | done |

## Rules (9)

| Rule | What it does | Status |
|---|---|---|
| A folder belongs to its deepest project | Otherwise its git checkout becomes one; never the home folder | partial |
| Every git task gets its own worktree | Folders without git get staged changes | done |
| First run asks about access | Per agent and access level, and lists what is not enforced | done |
| Second agent in a project asks once about sharing progress | That agent waits | done |
| Exact accept | Refused if files changed after the review; lists every effect first | done |
| Agents cannot change tasks | Detected through the process tree | done |
| One message limit | 6 MiB per message, 2 MiB per review, 4 KiB per memory | partial |
| Version mismatch | Says how to fix it, does not guess | partial |
| Usage loop limits | /loop stops after a failure and runs only while the terminal is open | todo |

## Protocol requests (26)

| Request | What it does | Status |
|---|---|---|
| `board` | Same as the pinned commit | done |
| `task` | Same as the pinned commit | done |
| `create` | Without `ownComputer` | done |
| `send` | Same as the pinned commit | done |
| `answer` | Same as the pinned commit | partial |
| `stop` | Same as the pinned commit | done |
| `retry` | Same as the pinned commit | done |
| `archive` | Same as the pinned commit | done |
| `setModel` | Same as the pinned commit | partial |
| `setEffort` | Same as the pinned commit | partial |
| `setAccess` | Same as the pinned commit | partial |
| `rename` | Same as the pinned commit | partial |
| `delete` | Same as the pinned commit | partial |
| `review` | Same as the pinned commit | done |
| `accept` | Same as the pinned commit | done |
| `approval` | Same as the pinned commit | done |
| `open` | **Changed:** no app to open | todo |
| `share` | Answers the sharing question | done |
| `switchAgent` | Same as the pinned commit | done |
| `fresh` | Same as the pinned commit | done |
| `undo` | Same as the pinned commit | done |
| `check` | Same as the pinned commit | done |
| `attach` | Same as the pinned commit | done |
| `remember` | Same as the pinned commit | done |
| `usage` | Same as the pinned commit | partial |
| `releaseNotes` | This tool's own notes | partial |

## Keys (19)

| Key | What it does | Status |
|---|---|---|
| enter | Start, send or open | todo |
| ctrl+j, option+enter | New line | todo |
| arrows, page keys | Move and scroll | todo |
| esc | Back | todo |
| tab | Switch agent for new tasks | todo |
| shift+tab | Plan first | todo |
| ctrl+o | Full tool output, or every project | todo |
| ctrl+y | Next task that needs you, keeping the draft | todo |
| ctrl+f | Jump to a task, project or action | todo |
| ctrl+v | Review queue | todo |
| 1-9 | Choose an answer | todo |
| ctrl+r | Search typed history | todo |
| ctrl+g | Write in $EDITOR | todo |
| / | Commands | todo |
| @ | Name a file | todo |
| ! | Run a shell command; on Windows, PowerShell | todo |
| ? | Every key | todo |
| ctrl+c twice, ctrl+d when empty | Leave; agents keep working | todo |
| a then y, r in review | Accept the shown change, or send feedback | todo |

## Terminal screen (7)

| Item | What it does | Status |
|---|---|---|
| Catch-up brief on return | Counts tasks updated since the last visit | todo |
| Questions, approvals and reviews from other projects | Shown with the project name | todo |
| Review queue | Remaining order shown from 132 columns | todo |
| 11 themes with preview, auto light and dark | And NO_COLOR | todo |
| Accent colors, status line, window title, Vim keys, cat | Preferences, readable only by this account | todo |
| Your own commands | .delegate/commands, .claude/commands, ~/.codex/prompts and skills; $ARGUMENTS and $1 to $9 | todo |
| Lost create receipts | /recover resends with the original ID | todo |

## Slash commands (61)

### Start work

| Command | What it does | Status |
|---|---|---|
| /both | Give one task to every agent and compare. Uses each one's limit | todo |
| /batch | Start one task per line | todo |
| /plan | Plan first: the agent proposes, you approve. /plan [task] | todo |
| /goal | Work until something is true: /goal all tests pass | todo |
| /new | Write a new task | todo |

### Steer a task

| Command | What it does | Status |
|---|---|---|
| /next | Go to the next task that needs you | todo |
| /recover | Retry unconfirmed submissions with their original IDs | todo |
| /start | Start or retry this task | todo |
| /stop | Stop the agent | todo |
| /switch | Continue with another agent: /switch codex [note] | todo |
| /fresh | Continue in a new session: /fresh [note] | todo |
| /compact | Free up context: a new session that gets the brief and the last report | todo |
| /fork | Try another direction in a separate task: /fork <what to do> | todo |
| /btw | Ask about this task without disturbing it: /btw <question> | todo |
| /loop | Repeat a message while this is open: /loop 10m <message>, /loop stop | todo |
| /attach | Give the agent files: /attach <path> | todo |
| /mention | Name a file in this project | todo |
| /rename | Give this task another name: /rename <name> | todo |
| /archive | Move this task to the archive | todo |
| /delete | Remove this task and its transcript for good | todo |

### Review and finish

| Command | What it does | Status |
|---|---|---|
| /diff | Show what changed | todo |
| /check | Have another agent judge this change: /check codex | todo |
| /accept | Review the change, then accept it | todo |
| /undo | Put back the files that accepting changed | todo |
| /recap | What was asked, what happened and what is left | todo |
| /copy | Copy the result, an earlier reply or its code: /copy, /copy 2, /copy code | todo |
| /export | Save the transcript as Markdown: /export [file] | todo |

### Agents and limits

| Command | What it does | Status |
|---|---|---|
| /agent | Choose the agent for new tasks | todo |
| /model | Choose the model | todo |
| /effort | How hard the agent thinks | todo |
| /permissions | What the agent may write to | todo |
| /usage | How much of each agent's limit is used | todo |
| /status | Agents, slots and what is waiting | todo |
| /terminal | Continue this session in the agent's own command line | todo |
| /claude | Open Claude Code here, then come back: /claude [prompt] | todo |
| /codex | Open Codex here, then come back: /codex [prompt] | todo |

### Project knowledge

| Command | What it does | Status |
|---|---|---|
| /remember | Tell every later task something about this project | todo |
| /memory | Edit the instructions agents read in this project | todo |
| /skills | Your skills and saved prompts. Each works with every agent | todo |
| /reload | Read skills, saved prompts and file names again | todo |
| /cd | Work in another folder: /cd <path> | todo |
| /pwd | Show the folder new tasks start in | todo |

### This terminal

| Command | What it does | Status |
|---|---|---|
| /tasks | Back to the task list | todo |
| /resume | Search every task and open one | todo |
| /find | Show only tasks that match: /find <text> | todo |
| /all | Show tasks from every project, or only this folder | todo |
| /details | Show or hide full tool output | todo |
| /theme | Choose the colors | todo |
| /color | Choose the accent color | todo |
| /config | Preferences for this terminal | todo |
| /statusline | Choose what the bottom line shows | todo |
| /title | Show or hide task counts in the window title | todo |
| /vim | Turn Vim keys on or off | todo |
| /pets | Show or hide the cat | todo |
| /history | Search what you typed before | todo |
| /open | Open the Delegate app here. **Changed**, see above | todo |
| /release-notes | What is new in Delegate | todo |
| /doctor | Check the app, the agents and this terminal | todo |
| /keys | Keyboard shortcuts | todo |
| /help | Every command | todo |
| /quit | Leave. Agents keep working | todo |

## Ready-made tasks (9)

| Command | What it does | Status |
|---|---|---|
| /review | Find real bugs in your changes, a branch or a pull request | todo |
| /security-review | Look for security problems in your changes | todo |
| /simplify | Clean up changed code without changing what it does | todo |
| /init | Write an AGENTS.md that tells agents about this project | todo |
| /verify | Run the app and prove a change works | todo |
| /run | Start the project and report what happens | todo |
| /debug | Find the cause of a problem: /debug <what is wrong> | todo |
| /deep-research | Research a question and cite sources: /deep-research <question> | todo |
| /pr-comments | Collect the open comments on a pull request | todo |

## Commands that open the agent's own command line (67)

These hand over the terminal and return. One mechanism serves all of them, so the work is the hand-over on each system, plus a test that every name resolves.

With their own launch rule (21): /mcp, /plugin, /hooks, /login, /logout, /update, /import, /ide, /fast, /voice, /feedback, /context, /remote-control, /steward, /autofix-pr, /ultrareview, /teleport, /apps, /experimental, /debug-config, /daybreak

Passed to Claude Code as typed (46): /access, /advisor, /artifact-capabilities, /artifact-diagramming, /artifacts, /auto-mode-setup, /autocompact, /chrome, /claude-api, /claude-approvals, /claude-in-chrome, /dataviz, /design, /design-login, /design-sync, /eval-builder, /fewer-permission-prompts, /heapdump, /insights, /install-github-app, /install-slack-app, /mobile, /motion, /output-style, /passes, /plugin-authoring, /powerup, /privacy-settings, /radio, /rate-limit-options, /remote-env, /run-skill-generator, /sandbox, /setup-bedrock, /setup-vertex, /skill-doctor, /slides, /stickers, /team-onboarding, /terminal-setup, /update-config, /upgrade, /usage-credits, /web-setup, /whiteboard, /workflow-authoring

Status: todo

## Names that only explain (14)

/worktree, /daemon, /schedule, /routines, /workflows, /approve, /tui, /scroll-speed, /restart, /reload-plugins, /share, /setup-default-sandbox, /ultraplan, /compact-mode

The texts for /daemon, /schedule, /routines, /workflows and /setup-default-sandbox mention the Mac app or macOS and must be rewritten.

Status: todo

## Other names for the same command (51)

/exit is /quit, /q is /quit, /retry is /start, /handoff is /switch, /rewind is /undo, /checkpoint is /undo, /cost is /usage, /stats is /usage, /clear is /new, /reset is /new, /continue is /resume, /agents is /tasks, /list-agents is /tasks, /subagents is /tasks, /bashes is /tasks, /ps is /tasks, /background is /tasks, /bg is /tasks, /side is /btw, /branch is /fork, /subtask is /fork, /app is /open, /desktop is /open, /settings is /config, /allowed-tools is /permissions, /approvals is /permissions, /cwd is /pwd, /changelog is /release-notes, /pet is /pets, /keybindings is /keys, /keymap is /keys, /add-dir is /attach, /memories is /memory, /code-review is /review, /ship:review is /review, /ship is /accept, /proactive is /loop, /checkup is /doctor, /presets is /skills, /reload-skills is /reload, /verbose is /details, /raw is /details, /focus is /details, /warnings is /details, /plugins is /plugin, /bug is /feedback, /ios is /mobile, /android is /mobile, /rc is /remote-control, /ship:steward is /steward, /tp is /teleport

Status: todo. Not counted in the total.
