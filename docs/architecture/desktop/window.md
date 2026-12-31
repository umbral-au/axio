# The Desktop window

See also [the parts of Desktop](../../architecture.md#desktop).

[Axio Desktop](../../../apps/desktop/README.md) builds in a separate Cargo workspace.
GPUI owns the window on all three platforms. macOS uses AppKit text
views. Linux and Windows share [Rust text views](../../../apps/desktop/src/portable/mod.rs)
for the composer, editor, review and conversation.

A [page](../../../apps/desktop/src/page.rs) such as Activity takes the place of the
chat and its panes without changing them. While one is open the chat counts
as not seen, so replies there stay unread and no question can be answered.
A command that needs the chat closes the page first. One that would act on
something the user could not see, such as sending, does no more than that.

GPUI sends keys and menu commands along the path from the root to the
focused element. If that element is no longer drawn, they stop at the
root, above the app’s own handlers. `keep_keyboard` in
[focus.rs](../../../apps/desktop/src/keys/focus.rs) runs only when GPUI reports that loss.
Nobody chose the next place, so the next Return must do nothing there. A
list or a page in front keeps the keyboard. A file gets it only if the lost
control belonged to its pane, as Find and the buttons above the text do, and
Changes keeps it in its own pane. After every other control it goes to the
conversation, or to the window’s own container if none is on screen, and
never into a shell.

So `note_pane` runs at the start of every `render`, while the last frame still
counts, and notes whether the keyboard is in the pane beside the chat. A control
that no frame ever had counts as outside of it. GPUI’s own
`focus_lost_restore_target` isn’t enough for this, because after a move to such a
control it still goes by the control before, and it says nothing about the
project.

A press of the mouse takes the keyboard before the click counts. A button
that goes away with its own click is wrapped in `leaves_keyboard`, from
[buttons.rs](../../../apps/desktop/src/ui/buttons.rs), so that whoever writes
in a file or a shell goes on there.

An approval or a question can go away while the keyboard is on one of its
controls. So
[card.rs](../../../apps/desktop/src/ui/card.rs) remembers the control that has
the keyboard together with the request that it was for. It keeps both while a
list, a page or a question of Axio's own is in front, which gives the keyboard
back to that control later. `follow_card` looks at every draw whether the
request is still the same. A whole click can come between two draws, so
`use_button` notes the button before it runs the command. `keep_keyboard` asks
`lost_card` first when a control is gone.

The keyboard then goes to the conversation, where a link is unselected. Only
whoever answered that very request with a whole click goes on in the message
box, if that is on screen. `answered` keeps the request once the agent gets the
answer, so a click on Cancel, on Stop or on a button that only opens the request
does not count. The button itself tells whether it was a click or a key. A mouse
that only comes up somewhere is no click, and a click while Return or Space is
down counts as a key. So does that of a screen reader, out of which GPUI makes
one of the mouse. `for_readers` on each button that answers or `acts` sends the
same events itself and says on which control they are. `leave_card` also tells `send_key` that the message box
has the keyboard only from now on, since the next Return can come before a frame
does. An answer to a question goes the same way. Behind a terminal that fills
the window or a file that covers the chat, the keyboard goes to the window's own
container, where Return does nothing.

`brings_to_front` in [ui.rs](../../../apps/desktop/src/ui.rs) says whether a
press only brings the window to the front. The rows of a list ignore such a
press, and so do Axio’s own questions, the buttons that send a message or a
note, queue or replace something, all others whose command `acts` and the link
that lets a turn go on without asking. Close, Cancel, Decline and the Stop
buttons take it, and so does a button or a row whose command `stops` something
that runs. That row has an identity of its own, so a press that began on it
can’t run the action that takes its place. On macOS the text of a conversation
never gets that press. Windows sends the press before it says that the window
is in front, so both are checked. X11 marks nothing and can report the window
first, and then the press counts. On Wayland GPUI also marks the first press
after somebody came back with the keyboard, until the pointer moves, so that
one is ignored too.

A window that changed takes clicks in its new places at once, while whoever
clicks still aims at the old ones. So a click on a button whose command `acts`
counts only if the button had been under that point for 300 ms when the press
began. `acts` stands in the [rules](#how-a-command-runs) and names what the
command is about: the chat, the open file, or something that it holds, such as
one picture. [aim.rs](../../../apps/desktop/src/ui/aim.rs) notes while a frame
is drawn where the button is and what it means. GPUI drops that note with the
first frame without the button. The time starts again with another meaning. If
the button only moves, each point keeps the time since when it has been on the
button without a break. `button_in` hands a button whose command `acts` to
`follow`, which asks the note at each press, so every one made there follows
the rule and the others get none of it. A press that comes too early, of any
mouse button, gives the keyboard to the conversation instead of the button,
also from one in `leaves_keyboard`. A later one of another button than the
left leaves the keyboard where it was. A key makes a click without a press of
the mouse and is not asked. The press of a screen reader counts at once, since
`for_readers` says whose it is. `button_in` asks for the mark while the window
is drawn, when it can't read what is open. So `acts` must not depend on that.
The note can: Save on the scratchpad only asks where to, so there is none.
Time counts here and not frames, since nothing tells when a frame is on the
screen, and a hidden window may get none. The time also runs while the window
is behind another one, so what changed there would count as seen. That is one
more reason why the press that brings the window to the front does nothing
else on them. `only_shows` in the same file leaves out Decline and what
`stops` something.

## How a command runs

Keys, menus, buttons and the rows of a list send a `Command` to `act` in
[main.rs](../../../apps/desktop/src/main.rs). An area has commands of its own
inside it, such as `Command::Voice`. `act` always takes the same steps:

1. An area can put another command in its place. While a page covers the chat,
   Find opens the search of Activity instead.
2. The area's `ready` checks whether the command can run. It also reads what is
   lost once something closes, such as the selected row in Files. Nothing has
   closed yet, and the command can end here.
3. The command's [`rules`](../../../apps/desktop/src/rules.rs) say whether the open
   list and then the page close. For some commands that is all they do.
   A choice made on a row of Settings, or in a list that the row opened, keeps
   the page whatever the area says.
4. `prepare` ends dictation, closes Find, keeps what was typed and clears the
   sidebar's text field, as far as the rules ask for it.
5. The area does the work, for example in `run_voice`. `act` itself does it for
   commands that belong to the window.
6. `act` shows what changed and notes the place in the editor for Back.

`Act` in [areas.rs](../../../apps/desktop/src/areas.rs) holds `rules`, `ready` and the
icon of a command. `Area` holds what an area adds to the window, such as keys.
Both have defaults, so an area only writes down what differs. A new area needs
a line in `Command`, in `of` beside `Act` and in `act`. If it adds something
to the window, it also needs one in `AREAS`.

## Add a list

Lists share one frame, with a text field above the rows. The
[dictation words](../../../apps/desktop/src/voice/dictionary.rs) are a short example.

1. In the area's folder, write a type for the list and implement `List` from
   [picker/list.rs](../../../apps/desktop/src/picker/list.rs). `title`, `field` and
   `nothing` have no default.
2. `field` returns a number and the spoken name of the text field. Use a number
   that no other field has. For a field with one line, add the number to
   `field` in [portable/model.rs](../../../apps/desktop/src/portable/model.rs).
3. If the rows depend on the text, return a function from `fill`. It runs after
   each change of the text. Otherwise open the list with its rows through
   `show_rows`, and the frame picks those that match.
4. To open the list, call `leave_list` and then `show_list`. `leave_list` closes
   the list that is open and returns where the keyboard was. It returns nothing
   while a question waits for its answer, and then no list opens.
5. Give the command that opens the list `OnList::Stays` in its rules. The same
   goes for commands that work on the open list.
6. Before a late result changes the rows, ask for the list again with
   `shown_mut`. Another list may have taken its place. The same kind may also
   have opened again, so compare the token in `loading` as well, as the
   [list of commits](../../../apps/desktop/src/commits.rs) does.

Over a page, `cover` in [cover.rs](../../../apps/desktop/src/ui/cover.rs) draws the
list above what was open. The page is laid out as before, but dimmed, below a layer
that takes the mouse, hidden from screen readers and passed over by Tab. So a page
needs no code for this. Whatever it does while it draws, such as moving the keyboard,
it leaves out while `covered` is true. `list_room` and `list_box` are the frame.

A row of Settings gets its look from `Form::of` in
[settings/list.rs](../../../apps/desktop/src/settings/list.rs), which goes by the command
and not by the words. Only the rows for notifications go by what the system
answered, in `Section::tells`. `Row::step` says which rows share one line as the steps of a
value. A new switch needs a line in `Form::of`, and the table of rows shows it.

The files in [tests/tables](../../../apps/desktop/tests/tables/mod.rs) list the
commands, rows, keys and lists that a person sees. They change only if a person
should see something else.

## Names and movement

Two small files in [ui](../../../apps/desktop/src/ui.rs) do this for every control:

- [tip.rs](../../../apps/desktop/src/ui/tip.rs) gives a control its spoken name and shows
  that name with the command's keys after a short wait. Write
  `tip(button(…), "Hide sidebar", &Command::Sidebar, cx)` and no `aria_label` of its own.
  The keys come from the bindings, through `shown` in
  [keys/shown.rs](../../../apps/desktop/src/keys/shown.rs), so no text repeats them. They are
  the ones that run the command where the keyboard is, and none if it has none there. A new
  command with keys needs a line in `action` there, and a test fails without it.
  A button that shows only a picture is a `named_button("find-next", "", "Next match", …)`,
  which adds the tip, and a test fails for a plain `button` without a text. With a text, it
  only has a tip while its command has keys, and so does a control given to `keys_tip`.
  For a label that runs no command, `label_tip(label, "50 of 100 pages", cx)` shows those
  words in the same way and has them read after the label's own text. The empty Send does that
  with both keys of the message box. With a draft, Send only has them read, because a tip would
  cover the end of the draft.
- [motion.rs](../../../apps/desktop/src/ui/motion.rs) moves what opens and closes. Use
  `glide(name, open, still, element, draw)`, where `draw` places the element for a value
  from 0 to 1. State changes at once and only the picture follows, so a click never waits.
  Give the rest of the window its final size in the first frame. Otherwise the terminal
  changes its size with every step. Nothing moves in window trials, while a request or
  question waits, or with less movement set in the system. Linux has no such setting that
  Axio can read, so nothing moves there.
