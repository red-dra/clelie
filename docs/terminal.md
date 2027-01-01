# Terminal reference

[Quick start](../README.md#quick-start) · [Using Clelie](guide.md) · [File checks](#independent-file-checks) · [Traces](#trace-persistence) · [Dashboard controls](#output-activity-and-trace)

## File access and host commands

Clelie's file tools and file sensors open workspace paths relative to directory
handles. They resolve existing relative links within the workspace, refuse
absolute links and parent traversal outside it, and reject symlink replacements
during the final [descriptor-relative open](https://man7.org/linux/man-pages/man2/open.2.html).
Regular files must have a single hard link. New files and directories default to
owner-only access. Choose an existing directory as your workspace root.

These protections cover file tools and file checks. They do not provide process
isolation, transactional edits or a stable snapshot under concurrent changes.
Keep control of the root, parent directories, mounts and trace location. Race
copying and winner synchronization still require exclusive control of the trees.

**Host execution is off by default.** Shell access and command verification
are separate permissions. Either can run code that reads files outside the project,
uses local services or connects to the network. The child environment is limited
to PATH, HOME, locale, terminal, temporary directory and timezone settings, with
configured credential variables removed. Credentials on disk may still be
readable. For hostile code, use an external sandbox with minimal mounts, no
credentials and restricted networking.

- **Restricted shell** lets the task owner call `run_command`. Use `/shell on`
  in terminal chat or pass `--allow-shell` to `clelie run`, `clelie relay` or
  `clelie race`.
  Clelie treats returned command output as external even on a nonzero exit.
  The existing session policy then blocks sensitive actions, including writes
  and further shell commands.
- **Trusted shell** is enabled by clicking **Shell:OFF** in chat. Click again
  to turn it off. You can also use `clelie chat --trusted-shell` or enter
  `/shell trusted`. Only enable this for projects and providers you trust.
  The owner can keep editing and
  running commands after shell output, including failed builds. Malicious output
  could influence the next command. Read-only peers and quarantined models stay
  restricted. Use `/shell off` to revoke trust. Clearing or exiting the chat also
  resets this grant. It is never saved with your model selection.
- **Host verification** requires `--allow-host-verifier` for `--verify-cmd` or the
  existing interactive verification command. This grant stays separate from the
  model shell. A passing command reports a successful exit. Editable tests,
  build scripts and hooks can influence that result. Only enable this mode for
  code you trust.

In the linked Clelie checkout, granting `--allow-host-verifier` enables the
[OpenSpec and Lean project checks](../verification/README.md). A custom
command or reference check takes priority. The same project command works
in a standalone checkout with `--allow-host-verifier --verify-cmd 'node verification/check.mjs'`.

## Independent file checks

Use `--verify-file WORKSPACE_FILE REFERENCE` for a check that executes no project
code. For example, add `--verify-file result.txt ../expected/result.txt` when the
working directory is the workspace. Clelie snapshots the external reference
before the first turn and compares the submitted file exactly, including line
endings. Both files must be UTF-8 and at most 16 MiB. Keep the reference under
evaluator control outside the workspace. This mode checks one file and cannot
be combined with host verification commands. General behavioral evaluation of
untrusted code requires a separate isolated evaluator.

## Trace persistence

To continue a completed discussion, use `clelie chat --resume-run RUN_ID`.
Repeat the flag in chronological order for multiple exchanges. Select the same
models in the same order and use the original workspace. Only use trusted local
traces. Clelie restores user prompts, final answers and the shell-output restriction.
It never executes recorded tools or automatically sends a new prompt.

Trace files can contain prompts, arguments, code and sensitive results. Use a
private trace directory outside the workspace. Each recorded event is appended
to a new per-run JSONL file and [synced](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_data)
before the live event callback. A failed write or sync stops the recorder.
Live token deltas are transient. This policy does not guarantee directory-entry
or device durability after power loss.

The process runner captures up to 2 MiB per output stream. Tool records retain
a UTF-8 prefix of up to 64 KiB plus a truncation notice. `output_bytes` counts the
tool result before trace clipping and `output_truncated` flags that clipping.
Older records lack the flag. `clelie_trace::replay` streams newline-terminated
records, reports an unfinished tail or a missing final event, and returns an
error on malformed complete records. It leaves the original file intact.

## Output, Activity and Trace

**Output** shows your prompts (↝) and completed replies (◈) in conversation order.
Use **↑/↓** to recall submitted prompts. Moving down past the newest one restores
your unsent draft. History lives in the current chat and resets when you clear it.
Use **PgUp/PgDn** or the mouse wheel to scroll Output.

Hold the left mouse button and drag within a pane to select visible text. Release
to copy it. **Esc** dismisses the selection. **Ctrl+Y** copies the selection or the
most recent completed reply, even while another request is pending.

**Trace** sits below Activity and follows model turns, intermediate replies,
tool calls, errors and verification. Provider-supplied thinking stays expanded.
Click **Thoughts ON** or type `/thoughts` to open the larger trace.
Scroll over Trace or use **Shift+PgUp/PgDn**. Click its title or press **F4** to
expand it, then use the arrow keys to scroll. **F4** or **Esc** returns to Output.
**Draft** marks work in progress and **Peer note** marks another stage's contribution.
The compact trace points to Output when the answer is ready. The expanded trace
shows the same text under **Final reply**, along with the model that wrote it.

The right-hand **Activity** panel follows your current session. Press **F3** or click its
title to switch between session and latest request. Scroll over the panel or use
**Shift+↑/↓** for more rows. Clearing chat resets all three panes.

- Time counts active work, excluding idle time between prompts. Token counts update
  after model turns. Cached input is included in input totals. A dash means no usage
  was reported, and a plus marks partial counts. These are local counters, not plan quotas.
- Agents are distinct model cards that started work. Each row shows turns and combined
  input and output tokens. Repeated turns by one model share a row.
- **Context** shows the latest estimated message tokens for that model as a percentage
  of Clelie's compaction threshold. It can fall when history is shortened or exceed
  100% when there are too few messages to compact.
- With multiple agents, **Share** shows each model's share of reported input and
  output tokens in the selected view. Models with no reported usage have no share bar.
- Tool counts include requested calls. Trace shows their results and any blocks.
  Skill reads count successful reads of `SKILL.md` through Clelie's file tool.
  They show which instructions were opened, without assuming the model followed them.

Clelie draws rounded **Context** and **Share** bars in cmux, Ghostty, Kitty and
WezTerm using the [Kitty graphics protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/).
Other terminals, tmux, screen and monochrome sessions use text bars with the same
percentages and animation timing.

See the [collaboration design and live results](adaptive-collaboration.md) and [earlier QA report](collaboration.md).
