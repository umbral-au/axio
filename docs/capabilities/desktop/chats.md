# Chats and prompts

These acceptance points belong to [AUT-037](README.md). See the [shared checks](verification.md) for points 1 to 32.

- **4.** Find and reopen saved sessions in the window after restart.

- **14.** Add selected file text to a draft as one undoable edit. Search
      this folder's saved prompts explicitly, including follow-ups.

- **21.** Page through this folder's saved chats and prompt search results.
      Reveal earlier messages and jump to the matching question even
      when an earlier reply quotes it. Page through large transcripts
      without replacing the current draft or changing recall order.
      Step through matches across pages of this chat, including earlier
      replies. Preserve the current page on no match or cancellation.
      Leave out of each page only what a turn below it shows whole, matched
      by the turn's name. A part without a name stays. Alpha.3 reads the
      new records and writes none of the names. A record without a name, or
      with an empty one, counts as unnamed, so a turn that came back may
      show twice.
- **Verification for 21.** The [page tests](../../../apps/desktop/src/chats/page/tests.rs)
  cover turns of Axio and of another agent: the same question from two
  windows, a stopped turn, a message across pages, pictures, a turn that
  never left, one sent again, a page without names, a name that two turns
  have and a search. Tests of [each](../../../apps/desktop/src/agent/tests.rs)
  [kind](../../../apps/desktop/src/agent/other/tests.rs) of turn cover what
  counts as whole, records that lack a line or miscount themselves, and a
  search that finds a message sent while the agent worked. One that needs a locally built
  [bundled engine](../../../apps/desktop/src/saved/tests.rs), and is left out otherwise,
  mixes turns from Desktop with one from a terminal.

- **23.** Remember the pins, archive choices and names that the user gives
      chats, independently of drafts and without a setting to find first.
      **New chat** reuses an untouched chat in the destination folder.
      Focus its prompt and put it first after pins in both the list and
      keyboard order. Keep chats with work, pending input or settings
      chosen there separate. Inherited choices alone allow reuse.
      A saved transcript that arrives later must leave the new chat in view.
      As each project opens or returns, list its open chats, pins, chats
      left open, chats with recovered follow-ups waiting and the five newest
      other saved chats across its worktrees.
      **Show more** reveals the page until the project closes.
      Keep the window usable, the draft, selection, keyboard
      and scroll position in place, and the session logs unchanged.
      Skip closed and folded projects. Keep readable chats available
      when one is damaged and offer a retry when the list fails.
      Show progress for slow reads, allow a refresh and reload a page
      displaced by deletion once the outcome is known.
      Say why a name can't be used while its field is open, and no longer.
- **Verification for a name that can't be used in 23.** The [trial of chat
  names](../../../apps/desktop/tests/window/chat_names.rs) tries one that is
  too long, then saves another one, cancels, starts a search and opens
  another chat, a new one and the scratchpad. An error about something else
  stays.

- **38.** Resume each project's saved chat without displacing new drafts.
      Identify recovered follow-ups waiting for a saved chat. Reopen
      a closed file past an unavailable one and keep the reading position
      when another tool inserts lines above it.
- **Verification for 38.** The [history trial](../../../apps/desktop/tests/window/history.rs)
  resumes two projects while typing in one. The [queue tests](../../../apps/desktop/src/drafts/queues/tests.rs)
  check counts before consent and after opening the matching chat.
  The [navigation trial](../../../apps/desktop/tests/window/navigation.rs)
  checks tab order, selection, Back and Forward, then inserts 20 lines
  above the visible row of a 400-line file and checks the row and cursor
  independently. [Project tests](../../../apps/desktop/src/project/navigation.rs)
  cover missing files, history limits, Unicode, unchanged lines after
  edits, line ends, repeated braces and duplicate destinations.
  They also verify that search still
  rejects stale results.

- **39.** Keep the reading position and selection in each open conversation.
      Follow changes to the reply without selecting unrelated words.
      Show elapsed time and mark a pause below the reply.
      Keep explicit Find and navigation requests ahead of incoming text.
- **Verification for 39.** The [reading trial](../../../apps/desktop/tests/window/reading.rs)
  checks a 120-paragraph conversation in both renderers. It switches
  chats and projects, changes status, inserts a tool step, replaces
  selected words and tests Find and Jump to latest during updates.
  Both views keep a selection in the last paragraph as it grows.
  [Turn tests](../../../apps/desktop/src/agent/other/tests.rs) distinguish
  a quiet reply from a running step. They check that a pause and a clock
  tick leave the text unchanged, including during a slow start. Stop,
  failure, disconnection and completion each clear the pause, and none of
  them takes a row away below the last words, also with a notice or a
  limit there. The native view test holds a selection as the clock crosses a minute and checks
  the scroll position during pauses at the end and partway up the reply.
  The portable trial also injects a wheel event before repaint.
  [Native view tests](../../../apps/desktop/tests/TranscriptView.m) and the
  [portable tests](../../../apps/desktop/src/portable/mod.rs) check the press
  before a drag, resuming at the end and staying put after a scroll.
  [Conversation events](../../../apps/desktop/src/transcript/events.rs)
  check that new words below the view belong to the current chat. The
  reading trial clicks Latest, checks the keyboard is in the message box
  and checks that Find and the end of the reply hide the button. Both
  renderers check that Tab brings a link above the button. The native test
  also resizes and zooms with a selection and with Find open.
  The after-send checks in both renderers contrast a new prompt with an
  incoming turn, fill the view with text and scroll away. They open the
  terminal, change the window and text size and empty a long draft. The
  prompt keeps its place each time, also when messages from before this
  window come above it or the oldest turn goes, and a reader who scrolled
  away or selected words keeps theirs. Native tests also check that another
  chat never inherits the space reserved for the reply.
  [Position tests](../../../apps/desktop/src/transcript/reading.rs) cover long
  selections, duplicate lines and combining marks. The [history trial](../../../apps/desktop/tests/window/history.rs)
  opens Find during a pending restore and checks the selected chat and focus.
  It selects words while the last page loads and checks that only a
  second jump clears them. The [agent trial](../../../apps/desktop/tests/window/agents.rs)
  chooses Jump to latest reply in Commands over a pending approval and
  checks that the question stays put and the message box stays unfocused.

- **42.** Insert a project-relative file name at the prompt caret, over
      selected text or in place of an explicit `@prefix`. Accept an
      optional line and column. Leave the prompt editable without
      attaching file contents, opening an editor or sending a turn.
      The shortcut also works in the editor, and Escape leads back there.
      Cancel stale picks and make each insertion one undoable edit.
- **Verification for 42.** [Path tests](../../../apps/desktop/src/files/paths.rs)
  cover token boundaries, Unicode, visible names and the 64 KiB limit.
  The [window trial](../../../apps/desktop/tests/window/paths.rs) checks the
  shortcut and pointer, Escape, focus, Undo and Redo, and an edit made
  while a file scan is pending in both text renderers. The [trial of
  typing](../../../apps/desktop/tests/window/typing.rs) presses the
  shortcut in a file, in a wide and in a narrow window.

- **43.** Move an unsent project prompt to another open, idle chat with
      an empty prompt. Preserve the cursor and undo history. Keep each
      chat's settings and follow-ups in place. Refuse stale choices,
      keep recovery age and priority, and never send during the move.
- **Verification for 43.** [Draft tests](../../../apps/desktop/src/chats/move_draft.rs)
  cover duplicate names, eligibility, deliberate selection, whitespace,
  titles and queued messages. [Recovery tests](../../../apps/desktop/src/drafts/tests.rs)
  check the storage limit, expiry and reopening. The [window trial](../../../apps/desktop/tests/window/transfer.rs)
  exercises keyboard and mouse moves, cancellation, stale input, cursor
  position, Undo and Redo in both editors.

- **59.** Drop up to 16 project files into a project prompt. Insert only
      relative names in one undoable edit. Reject the entire list if
      any name is unsafe. Leave newer edits untouched and never send.
- **Verification for 59.** [Path tests](../../../apps/desktop/src/files/paths.rs)
  cover links, exclusions, ordering and size limits. [Native tests](../../../apps/desktop/tests/TextViewUndo.m)
  check drag types, marked input and stale selections. The [window trial](../../../apps/desktop/tests/window/paths.rs)
  exercises both editors with synthetic drops, Undo and a newer draft.

- **70.** Keep what a person looks at or points at in place. A message, a
      longer prompt or a pane beside the chat moves neither the prompt's
      buttons nor the end of the chat, as long as there is room. In a small
      window with a terminal or a long prompt they can still move. A row
      read further up stays on screen. A file opened in Changes stays
      under the pointer although the one above it closes. In an empty chat
      show the logo whole or not at all, and no message or message box on
      top of the greeting. Say to the person, not to the model, why a
      step was blocked, and offer to change what a **Read only** chat may
      do. Find projects, chats and settings in Commands.
- **Verification for 70.** The [reading trial](../../../apps/desktop/tests/window/reading.rs)
  opens a pane and lengthens the prompt with both text renderers. It
  checks the last line as a confirmation appears and clears, with and
  without an error, and that the header shows all of a confirmation or
  none of it from the smallest width up, with text at 100, 120 and 150 %.
  [Layout tests](../../../apps/desktop/src/ui/room.rs)
  also check short windows and offers. The
  [turn trial](../../../apps/desktop/tests/window/other_agents.rs) checks
  that a confirmation in a short window moves no question and leaves the
  time it has been on screen alone.
  [Native](../../../apps/desktop/tests/TranscriptView.m) and
  [portable](../../../apps/desktop/src/portable/mod.rs) tests check
  that only the pressed Copy link changes and the text stays put. The
  [interaction trial](../../../apps/desktop/tests/window/interaction.rs) measures
  the buttons with and without messages and presses the empty part of the
  prompt box. The [trial of an empty
  chat](../../../apps/desktop/tests/window/empty_chat.rs) measures the logo,
  the title, the hint and messages at 730 × 470 and 1,024 × 720 pixels, also
  beside a file, with text at 100 and 150 %. The [window trial](../../../apps/desktop/tests/window/changes.rs)
  opens one long file after another. [Agent tests](../../../apps/desktop/src/agent/tests.rs)
  cover blocked steps and [command tests](../../../apps/desktop/src/picker/commands.rs) what
  Commands finds.

- Send with Return from the message box, or make a new line with it if the
  user chose that in Settings. Another key sends in both cases. Return
  never sends while a word is being composed or ends one, while it is held
  down, from an open list, behind a question, or right after the keyboard,
  another chat, a recovered draft, dictated words, a picture or the name
  of a dropped file came to the box or failed to, and does nothing in an
  empty box. Pasted and dictated line
  breaks stay text. No key sends or queues while a dropped file is looked
  up, while Axio records or while words are written down. That goes on.
  The other key sends once for each press, also when it chose something
  from a list before, and not while a word is being composed or from the
  field for an answer to an agent. The fields for the name of a chat and
  for searching chats have the keyboard from the moment they open. What is
  pressed before they are drawn never reaches the message box.
- **Verification for Return.** [Unit
  tests](../../../apps/desktop/src/prompt/send_key.rs) cover which press
  sends, what a message waits for and the hint. [Key tests](../../../apps/desktop/src/keys/names.rs)
  check that only the message box has it and that the names of the keys
  come from the table of shortcuts. The [history
  trial](../../../apps/desktop/tests/window/history.rs) sends with Return,
  holds it down, tries it right after another chat came up or the window
  came back, behind a question, at the end of a composed word, while a file is on its
  way and right after its name came, and tries the setting. On Linux and
  Windows [more presses](../../../apps/desktop/tests/window/presses.rs), in a
  trial of their own, go on from a list, from the setting itself, from a page that closed, from
  another app, from an accent that nobody saw, beside an open field for a
  name, in the moment a field for a name or a search opens, and right
  after a draft was recovered or a picture was pasted. The [navigation
  trial](../../../apps/desktop/tests/window/navigation.rs) checks with both
  text renderers that these two fields don't wait for a frame. The [dictation
  trial](../../../apps/desktop/tests/window/dictation.rs) does so with
  words, from the recording on. [Text
  tests](../../../apps/desktop/src/portable/model/tests.rs) cover the end
  of a composed word and pasted line breaks on Linux and Windows, a [native
  test](../../../apps/desktop/tests/TextViewUndo.m) pasted and dictated ones
  on macOS, and [writing tests](../../../apps/desktop/src/voice/writing.rs)
  what dictation makes of a line break. How AppKit hands Return to the
  text on macOS has no automatic check.

- Keep letters meant for the chat out of a file. When the window gets too
  narrow for the chat and the pane beside it, the one with the keyboard
  stays in front. In the chat that is the message box, the conversation, a
  question of the agent or Find for the conversation, also while a list or
  a page is in front of them. The pane comes back with the room, and Find
  for the file goes and comes with it. Soon after, a file without edits is
  loaded again if it changed on disk. Edits stay, and a file that is gone
  from the disk keeps its last text with a warning. The pane stays away if
  somebody opened another one meanwhile, or deleted its last file in Axio.
  A dictation goes on while somebody resizes the window. A command such as
  opening the sidebar ends the recording.
- **Verification for a window that gets narrow.** [Unit
  tests](../../../apps/desktop/src/project/open_files.rs) check that a pane
  makes way and comes back once. The [trial of
  typing](../../../apps/desktop/tests/window/typing.rs) opens the sidebar
  with the keyboard in the message box, the conversation, Find, an answer
  and the choices of a question, and with Settings in front. It resizes the
  window with the keyboard in the message box and with a list in front of
  that or of an approval. It checks the file, the letters and what is on
  screen, runs the Save copy command before the next frame, and compares
  the text of two projects after a switch. A notification click that waits
  for Find must leave the chat alone, and a folder must unfold whose
  listing is still read when its pane comes back. The [dictation
  trial](../../../apps/desktop/tests/window/dictation.rs) makes the window
  narrow during a recording with made-up speech, and runs that command and
  lets the words arrive before the next frame.

- Keep the next key harmless when the control with the keyboard goes away.
  The keyboard then goes to the conversation, or to the window if none is on
  screen. It never goes into a shell, and into a file only if the control
  belonged to that file. A click on **Hide sidebar**, **Show sidebar**,
  **Dismiss**, **Copy session ID**, **Search saved**, **Cancel sign-in**, or
  **Send next** and **Pause** of the queue leaves it where it was. The
  shortcut for Stop leaves an open list and a name in the sidebar as they
  are. Over a page they close together with it, except for a list other than
  Commands in front of Settings, which stays with that page. A Return that
  still waits in a list opens nothing after the shortcut. **Dismiss** leaves
  a list, the field in the sidebar and Find open. **Pause** leaves a list
  open too. The other buttons close it, which gives the keyboard back to
  where the list was opened, also to a shell. **Jump to changed line** leaves
  Commands open when there is no such line any more.
- **Verification for a control that goes away.** The [trial of a lost
  keyboard](../../../apps/desktop/tests/window/lost.rs) presses Return after
  each case, with an unsent line in a shell that fills the window and with an
  open file, and types on after a click. It only presses **Copy session ID**, **Send
  next** and **Search saved**, and lets go beside them. **Pause** and
  **Cancel sign-in** have no step of their own. It clicks **Dismiss** over
  Commands, a chat's name and Find, and chooses **Jump to changed line**
  without such a line, also in front of Settings. It lets go of Return on
  **Run once** after a press on **Copy session ID**, **Dismiss** and **Hide
  sidebar**, which approves nothing. The [trial of
  Stop](../../../apps/desktop/tests/window/stopping.rs) presses the shortcut
  over a commit message, over a list in front of Settings, over a chat's
  name, over Commands and a search in front of a page, and while **Quick
  open** waits.

- Take no Return for a list before somebody could see it for 0.7 seconds,
  counted from the first frame that shows it. The shortcut of the list
  itself lifts that, and so does typing or moving to a row in a list that
  somebody asked for. In a list that comes by itself and in the question
  before a replacement, typing or moving lifts it only for a row that
  stops something. The time starts again when the open list turns into
  another one. A Return that comes too early changes
  nothing and is not kept for when the rows have arrived.
- **Verification for a list that just opened.** [Unit
  tests](../../../apps/desktop/src/picker/early.rs) cover the time and what
  lifts it. The [trial of lists](../../../apps/desktop/tests/window/lists.rs)
  presses Return right after ⌘P, ⇧⌘F and ⇧⌘M, twice on a row of Commands,
  after a button, without a key as from the menu bar, on models that came
  after a check, on an empty note, in the preview of a replacement and
  after another filter of Activity. The [trial of
  set-ups](../../../apps/desktop/tests/window/worktree_setup.rs) presses it
  on Cancel and on what starts the agent.

- Count a click on a button that sends, saves, replaces, archives,
  declines or removes something at once, or that interrupts or restarts a
  shell, only if the button had been under that point for 0.3 seconds when
  the press began. Start the time again when the button means something
  else at the same place, and keep it when the button moves and the point
  stays on it. Drop a click that comes too early, and say so for Send.
  Give the keyboard to the conversation after a press of any mouse button
  that comes too early, or to the window in a chat without messages, so
  that the next key does not do it either. Leave it where it was after a
  later press of another button than the left. Take no click if the right
  button goes down and up while the left one is held. Count the press of a
  screen reader at once, and Save on the scratchpad, which only asks where
  to. Let the click that brings the window to the front do nothing else on
  these buttons, except on those that decline or interrupt.
- **Verification for a button that has just appeared.** [Unit
  tests](../../../apps/desktop/src/ui/aim.rs) cover the time, small moves,
  another meaning, Save without an open file, and which commands need it
  whatever is open. The [trial of such
  clicks](../../../apps/desktop/tests/window/aim.rs) presses the mouse
  where a file covered Send, at once, held for longer and 0.4 seconds
  later. After an early press of either button it looks where the keyboard
  is, and presses Space or Return at once and again 0.8 seconds later. It
  does the same after an early press on Remove in a chat without messages.
  It clicks Send after it moved by a line, Resume twice, Send and Archive
  of another chat, Save of another file, Replace all after its row came
  back, Remove on the picture that took the place of another, and Decline.
  It holds the left button on Send and on Decline while it presses the
  right one, lets go of either first on Send, and holds Return while it
  clicks Decline with either. With Return down on **Run once** it presses
  the right button on Decline, which approves nothing. It types in the
  file after the right button on Save. It clicks Archive, Save and Decline
  in a window behind another one. It presses Send as a screen reader does
  as soon as Send is there, and the [trial of the
  keys](../../../apps/desktop/tests/window/keyboard.rs) does so with
  Decline. Interrupt and Restart have only unit tests. No trial covers
  that GPUI hands the press of a screen reader to a button.
