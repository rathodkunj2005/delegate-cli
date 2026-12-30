0.2.2

- A task no longer fails when the background service ended while the task's folder was being made.
- MIT license.

0.2.1

- Hints and help use the name the program was installed under, such as `delegate-cli` next to the Mac app's `delegate`.
- Waiting out a usage limit also follows the agent's own limit signal, not only its message.

0.2.0

- Installs with one line on macOS, Linux and Windows.
- Projects: a name, an optional folder and instructions every task gets. `delegate project`, `/project`, `/move`.
- The window has parts: projects (ctrl+b), live changes (ctrl+l) and a terminal (ctrl+t).
- A task that hits its agent's usage limit continues by itself after the reset. `delegate settings limit` changes that.
- `/commit`, `/push` and `/pr` publish an accepted change. Pushing always shows where it goes and asks first.
- `delegate diff --now` shows changes while the agent works.
- A short opening animation. `/config` turns it off.

0.1.0, not released

- The full screen: task list, task page, review queue, questions, 11 themes, and every slash command of the Mac app's `delegate`.
- Commands draw their output in color in a terminal, and stay plain in a pipe.
- The first version of delegate that runs without the Mac app: tasks, reviews, accepting and undoing.
