# delegate

Hands work to Claude Code and Codex from the terminal, and keeps it going after the terminal closes. One Rust program, no Mac app needed.

It is not finished. On macOS you can start, watch, review, accept and undo tasks. The full screen and slash commands are missing, and Linux and Windows have only been type-checked. [PARITY.md](PARITY.md) has the exact count, and [PLAN.md](PLAN.md) what comes next.

```sh
cargo build --release
target/release/delegate "fix the tests"
target/release/delegate help
```

It needs `git`, and Claude Code or Codex signed in. Each task works in its own copy of the project. Accepting does not commit unless you run `delegate settings commit on`.

Tests use a scripted agent and no model:

```sh
cargo build --examples && cargo test -- --test-threads=2
```

Open question: whether Claude Code can be kept inside its folder on Windows. Until then the tool says that nothing limits it there, and asks first.
