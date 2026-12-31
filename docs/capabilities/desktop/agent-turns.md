# Agent turns and approvals

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **1.** Stream and interrupt turns, resume the same session and refuse agent
     shell commands and writes by default. Stop a turn with one click, and
     never with a click meant for Send. Ask first after the shortcut, and
     take a new press of it as the answer. Never take a click or a key that
     was meant for Stop as an approval, a message or a command. Say that a
     turn is stopping only until it is over, and leave what was said since.
- **Verification for 1.** [Stop tests](../../../apps/desktop/src/turns/stop/tests.rs)
  cover how long Stop must have been offered and fast clicks. Those of
  [Axio's questions](../../../apps/desktop/src/decision.rs) cover which press of
  the shortcut is new. The `stopping` [window trial](../../../apps/desktop/tests/window/stopping.rs)
  clicks where Send became Stop and back, and presses Return, Space and Tab
  after the shortcut in the message box, on **Queue**, in an open file, before a
  large terminal and on the button that allows something. It also holds the
  shortcut down and presses it again once the next turn runs. It ends a
  stopped turn with a later message, an error, the next turn, another chat
  and a closed project beside it, and reads what Axio still says.

- **13.** For an explicitly reviewed turn, show the exact command or full
      hunk, confirm each action separately, reject stale answers and
      report individual tool outcomes. Respect existing denials. Once the
      turn was asked to stop, run nothing on a yes, whoever gave it. If
      another window gave one just before, never say that the action did
      not run unless the engine reported that. If a stop cannot be passed
      on, say that the turn still runs, keep its question, let the user try
      again and answer nothing for them from then on. Refuse
      a hunk over 1 MiB or with characters that do not show, and give the
      model and the user each a reason they can act on. In a turn that
      works without asking, never refuse a hunk for its length. If it has
      to wait, say how many lines are not shown and confirm it twice.
     Let the user allow one command in one chat after showing all of it.
     Run it again only when its text is the same, mark each such run, keep
     deny rules in force and forget it with the chat.
     Name the chat in a question about its permissions or web search, so
     that no name reads as words of Axio. Count the answer for that chat
     only, and say so when it changes nothing.
- **Verification for the chat's name in 13.** [Question tests](../../../apps/desktop/src/chats/asked.rs)
  cover line breaks, characters that do not show, quotation marks, long and
  empty names, private drafts, another chat in the same place and a turn that
  began meanwhile. The [access trial](../../../apps/desktop/tests/window/access.rs)
  answers both questions after another chat took the place or the screen, and
  once while a message waits for a turn in another chat.

- **51.** Optionally decline one reviewed action with a confirmed instruction
      for the agent. Leave the draft and other reviews alone. Reject
      duplicate fields and refuse notes attached to approvals.

- **52.** Include saved replies only on explicit request. Identify the speaker
      and show a short redacted excerpt. Discard stale results and
      navigate to the matching page on the active branch.
- **Verification for 51 and 52.** [Review tests](../../../apps/cli/tests/cli/desktop.rs)
  cover decisions and tool results. The [workspace trial](../../../apps/desktop/tests/window/reopen.rs)
  exercises cancellation and stale confirmations. [Search tests](../../../apps/desktop/src/saved/matches.rs)
  and the [history trial](../../../apps/desktop/tests/window/history.rs) check
  excerpts, scope and opening the matching reply.

- **66.** Show a turn's text, steps and command output in the order they
      arrived, also once it ends. Fold long runs of finished reads and
      searches into one line and the output of a command that succeeded.
      Always show a step that did not end well. Never fold where the user
      reads, and say when more steps ran than are listed.
- **Verification for 66.** [Agent tests](../../../apps/desktop/src/agent/tests.rs)
  cover the order during and after a turn, a reply sent again, code
  block links, folding, output and steps past the limit. [Chat tests](../../../apps/desktop/src/chats/chat.rs)
  count Find matches in that order. The [reading trial](../../../apps/desktop/tests/window/reading.rs)
  ends a read under a reader and opens long output in both renderers. The
  [native conversation test](../../../apps/desktop/tests/TranscriptView.m) checks
  that opening output keeps the page and the chosen link.

- **67.** Show why a command failed. Keep indentation, paths, commits and test
      names, and show the first and last lines of long output with the
      rest one step away. Hide every shape of secret that the engine or
      Desktop knows, before shortening, and hide what cannot be told from
      one.
- **Verification for 67.** [Output tests](../../../apps/desktop/src/agent/redact/tests.rs)
  hold a table of lines that must show and one of secret shapes that must
  not, also behind slashes, file endings and exempt names. Random keys
  with slashes are never taken for a path there. They also cover private
  keys across the cut, long lines and the limits. The
  [reading trial](../../../apps/desktop/tests/window/reading.rs) opens and closes
  the middle of a long output in both renderers.

- Say above a turn which files changed since Axio's last edit and which
  instruction files it follows, each only when it is new. Say when one of
  the agent's own commands may have changed a file. Warn when an
  instruction file is cut or left out. Say between the steps what a summary
  of earlier messages did, and beside the turn's cost what the whole chat
  has cost. Never move words that already show.
- **Verification.** [Tests of these lines](../../../apps/desktop/src/agent/news/tests.rs)
  cover what counts as new, turns that end early, names that look like
  links and each result of a summary. The [agent trial](../../../apps/desktop/tests/window/agents.rs)
  runs the bundled helper with a scripted model, changes a file between
  two turns and opens it from the line. A summary and the cost of a chat
  have no trial with the helper.
