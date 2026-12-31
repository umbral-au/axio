# Settings, accounts and shortcuts

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **19.** Change text size between 85% and 150% while retaining editable
      text, undo history and search queries. Resize the shell grid. Restore
      the size of a saved layout only until somebody has chosen one.
      Keep the text of a short field in its middle at each size. On a Mac it
      stays on one line that moves sideways with the caret, without scroll
      bars. The title of a pull request wraps, and shows two lines where they
      fit.
- **Verification for fields in 19.** The [native test](../../../apps/desktop/tests/TextViewUndo.m)
  gives short Mac fields their place in a window like the app's, also under
  its title bar, at every size. It checks the first frame, empty and filled,
  the keyboard, a narrower field and another size. A title goes from one line
  to two and back by typing, Undo, Redo, a composed word, a new width and a
  new size, with its selection and undo steps as they were. In four fields
  long text keeps its line and its caret in sight at every size, in a new
  width, by letter, word, Home and End, after typing, Undo, Redo and a
  composed word, and when the same view shows a text that wraps before or
  after. Text of several lines keeps its place there.

- **27.** Show settings by section, with the scope and current values.
      Search all sections. Offer one row per available action in Commands,
      using the state when the list opens. Start with opening a project on
      the scratchpad and a new chat in a project. Keep shortcuts available.
      Change text size, toggle the sidebar and reset the window layout
      directly. Change line wrapping in the editor or go to the setting
      when the editor is hidden. Open shortcuts, worktree setup, recovery, names
      and pins there. Stop a running turn with the menu’s question.
      Keep the search and keyboard on a switch as its value changes.
      Ask the system and the disk for values when the page opens, when the
      window comes back and after a change, not while drawing.
      A held key, the second of two quick presses, also when the first
      closed a list or question over the page, a key from before the
      window came back and a click that only brings it to the front change
      nothing.
      Let a row look like what a press on it does: a switch, a value with its
      steps or a way to a list, a page or a question. Give a value one row,
      whose buttons stay in place while they are pressed.
      Escape restores the chat, draft, scroll position and keyboard.
      Open a row's list or question above the page. Under a list the page stays
      in sight and in place, dimmed. No press, wheel, drag, key or screen reader
      gets to it, and it goes on as before once the list closes. Choosing, answering and
      cancelling lead back to that row with its new value, or to the search
      field if the row is gone. Only resuming a project leaves the page. Open
      the list of models only over the same opening of the page and the same
      chat. Once a project is forgotten, count no quick second key or click on
      the row that takes its place, whichever way led there. Find a row whose
      choice renames it by both names.
      Show a searchable, read-only list of this build’s keyboard shortcuts.
      Keep each choice as it is made, and an edge once it is let go. Change
      only its own value in the file, also between two windows, and leave
      unknown ones as they are. Once one is kept, no project's copy brings
      its sizes back. Say so if a choice can't be written or a value isn't
      known. An unknown one never makes Return send, runs startup files,
      signals, speaks or listens. Ask before a reset and say what stays.
- **Verification for 27.** [Row tests](../../../apps/desktop/src/settings/tests.rs)
  check chat values, provider dialogs, permissions, zoom limits and that
  resetting settings asks first. [Command tests](../../../apps/desktop/src/picker/commands/tests.rs)
  check names, icons, availability and search results with and without a
  running turn and queued messages. They check each prefix of send, delete,
  remove, names and pins. Two initial letters of the verb or the whole
  word “names” or “pins” let the usual order decide. When no match can
  be selected safely, Return waits for a selection. The [Stop trial](../../../apps/desktop/tests/window/stopping.rs)
  checks a held Return, the question and cancelling it. The [table trial](../../../apps/desktop/tests/window/settings_page.rs)
  matches each row to search and Commands, checks its spoken label and that
  its form fits its command. It also presses the buttons of a value fast and
  by key, in small windows too, and goes on from a search that has nothing to do.
  It checks that Files and Changes reappear behind a full-height terminal,
  including under Settings, and close when already visible. The
  [worktree tests](../../../apps/desktop/src/worktrees/switch.rs) check that
  the switcher starts on a worktree and lists removal last.
  The [window trial](../../../apps/desktop/tests/window/reopen.rs) checks
  focus, settings values, quick second presses, keys held since Commands, a
  question or another page, a click from another window, returning to the
  chat and the file selected before Settings opened. [Press tests](../../../apps/desktop/src/question/press/since.rs) and
  [more presses](../../../apps/desktop/tests/window/presses.rs) check held
  and repeated send keys when returning from a page.
  [Agent questions and approvals](../../../apps/desktop/tests/window/other_agents.rs)
  wait behind the page. The [dictation trial](../../../apps/desktop/tests/window/dictation.rs)
  checks that typing doesn't look for the speech model again. [Notification](../../../apps/desktop/tests/window/notify.rs)
  and [voice](../../../apps/desktop/tests/window/voice_settings.rs) trials
  use made-up inputs.
- **Verification for lists over a page in 27.** The [trial of a covered
  page](../../../apps/desktop/tests/window/covered.rs) opens Commands over
  Settings, a search there and Activity. It compares places, scroll position,
  row, section and search before, under and after the list, clicks and turns
  the wheel beside it and goes on with Tab. The [trial of small
  windows](../../../apps/desktop/tests/window/narrow.rs) checks that the cross
  of a list and every button of the sidebar and of a request stay whole. What
  a screen reader finds under a list is only checked on macOS.
- **Verification for choices in 27.** The [table of rules](../../../apps/desktop/tests/tables/commands.txt)
  names the one row that leaves the page and the choices in a list that lead
  back to it. The [sign-in trial](../../../apps/desktop/tests/window/stay.rs)
  opens the lists of models and levels after a real look at them, answers and
  cancels questions, changes the layout and forgets projects with two quick
  keys, two clicks and a way over the search. It also takes rows away under a
  list and a question. The [set-up trial](../../../apps/desktop/tests/window/worktree_setup.rs)
  and the [dictation trial](../../../apps/desktop/tests/window/dictation.rs)
  check that their rows show what was just chosen.
- **Verification for keeping in 27.** [Preference tests](../../../apps/desktop/src/storage/preferences.rs)
  cover unknown names and values, files that are damaged, unreadable or
  newer, two windows at once and what an earlier version needs. The [choices trial](../../../apps/desktop/tests/window/choices.rs)
  starts Axio seven times, with copies of projects that have other sizes. It
  drags the sidebar's edge and lets go inside and outside the window. It also
  locks the folder for the first choice, later ones and a reset, while the
  file gets a choice from another window.

- **31.** Choose the model and reasoning per chat. Distinguish retry output,
      declines, blocks, errors and stops. Show reported usage and cost.
      Show how full the current model’s context window is when known, and
      nothing while Axio doesn't know which model the default stands for.
      Leave estimates out and warn from 80% in words as well as colour.
- **Verification for context in 31.** [Report tests](../../../apps/desktop/src/agent/fullness/tests.rs)
  check both kinds of turn, replacement counts, model and chat changes, the
  default model and a failed look for it, a turn that has only begun, unknown
  sizes, estimates, large counts and reading an existing turn. The
  [context table](../../../apps/desktop/tests/tables/context.txt) checks
  the visible and spoken text. [Conversation tests](../../../apps/desktop/src/ui/conversation.rs)
  cover when the label gives way to the controls.
- **Verification for the names in 31.** The buttons for the model and the
  reasoning stay as wide as with nothing beside them. The [message box
  trial](../../../apps/desktop/tests/window/message_box.rs) compares their
  width with and without the key that sends and the model of the last turn,
  for a usual and a long name, at three window widths, at 100 and 150 %, while
  a turn runs, and as Files takes room from the chat step by step. The [launch
  trial](../../../apps/desktop/tests/window/launch.rs) checks the button for a
  new worktree in the same row. The message box trial also holds Stop until
  Settings covers it, and the [press trial](../../../apps/desktop/tests/window/presses.rs)
  does so with Send. Neither press counts later.

- **62.** On macOS and Linux, give agent commands and Git hooks the PATH of
      the user's own shell when the app inherits only system folders.
      Take no other variable, never hold up the window and never run a
      turn with the short PATH before the shell answers. Open terminals
      as login shells with startup files and the user's SSH agent, or as
      clean shells by choice. Keep the app's other variables out of both,
      and the agent out of the PATH lookup and clean shells.
- **Verification for 62.** [Shell tests](../../../apps/desktop/src/shell/tests.rs)
  cover startup noise, hangs, failures, unusable entries and withheld
  variables with fake and installed shells. [Terminal tests](../../../apps/desktop/src/terminal/session/tests.rs)
  check startup files, the clean shell and the bundled setup check. The
  [window trial](../../../apps/desktop/tests/window/access.rs) runs a turn that
  needs a tool from a startup file. The [package check](../../../apps/desktop/package.py)
  starts the Mac app with Finder's PATH.

- **68.** Keep shortcuts and menu commands working after a click removes the
      control that was clicked. Move the keyboard to the open file, or to
      the prompt, only when its old place is gone. Save an edited file
      that another pane covers and name it.
- **Verification for 68.** The [window trial](../../../apps/desktop/tests/window/clicks.rs)
  clicks through Changes, the editor, the sidebar and a narrow window with
  both text renderers, then saves and opens Commands by shortcut. It
  checks that a refresh leaves the keyboard in the prompt, the terminal, a
  picker and a button that stays. The [agent trial](../../../apps/desktop/tests/window/agents.rs)
  does the same after Stop. A [file test](../../../apps/desktop/src/project/open_files.rs)
  covers which file Save writes. What VoiceOver says when the keyboard
  moves has no automated test.

- **71.** Save or remove a built-in provider's API key in the window, from the
      clipboard and only when asked. Keep it where `axio auth set` does,
      never show it and never pass it as an argument or a variable. Offer
      it when a prompt or a finished turn lacks the key, and keep the
      draft. Say when the provider's variable comes first.
- **Verification for 71.** [Key tests](../../../apps/desktop/src/settings/api_key.rs) cover
  what counts as a key, where one comes from and the pipe to the helper.
  On Linux they also save and remove a made-up key with the engine, and
  the [window trial](../../../apps/desktop/tests/window/agents.rs) does so in the
  dialog. [Model tests](../../../apps/desktop/src/models/choice/tests.rs) and
  [agent tests](../../../apps/desktop/src/agent/tests.rs) cover when Axio offers
  it.
