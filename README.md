# delegate

Hands work to Claude Code and Codex from the terminal, and keeps it going after the terminal closes. One Rust program, no Mac app needed.

Bare `delegate` opens the full screen: tasks by what they need, a message box, and 62 slash commands (`/` lists them, `?` shows the keys). In a pipe, every command prints plain text or JSON instead. [PARITY.md](PARITY.md) compares it with the Mac app's command: 242 of 254 rows done, 9 written but not fully tested, 3 changed because there is no app.

On an M-series Mac the first screen is drawn 13 ms after launch and a key shows up in 0.3 ms (medians of 15 runs, release build).

```sh
cargo build --release
target/release/delegate
target/release/delegate "fix the tests"
target/release/delegate help
```

It needs `git`, and Claude Code or Codex signed in. Each task works in its own copy of the project. Accepting does not commit unless you run `delegate settings commit on`.

Tests use a scripted agent and no model:

```sh
cargo build --examples && cargo test -- --test-threads=2
```

Open question: whether Claude Code can be kept inside its folder on Windows. Until then the tool says that nothing limits it there, and asks first.
