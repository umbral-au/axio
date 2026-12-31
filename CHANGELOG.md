# Changelog

Notable changes to Axio, newest first. Each release lists breaking
changes first. A newer change waits in `changelog.d` until its release
([how to write an entry](CONTRIBUTING.md#changelog-entries)).

## 0.1.0-alpha.4 (unreleased candidate)

Axio is a coding agent. You ask for a change in plain words, and it reads
your project, proposes edits and runs commands. By default it asks you
before each edit or command. It needs a model: your ChatGPT plan, an API
key, or a server on your own machine. This is an early alpha for people who
like to try things.

### If you use the app from `0.1.0-alpha.3`

**Update, because a key or a click could do something you didn't mean.** If
you hid the sidebar while the keyboard was on a chat there, the next Return
could run a line that waited in a large terminal, or change an open file.
The second of two quick presses of Return could choose from a list you had
not seen yet. And if the question about an action moved under your pointer,
a click meant for something else could allow it. `0.1.0-alpha.3` has these
faults. Now such a press does nothing, and you press again
([#364](https://github.com/umbral-au/axio/pull/364),
[#368](https://github.com/umbral-au/axio/pull/368),
[#371](https://github.com/umbral-au/axio/pull/371)).

**[Return now sends](apps/desktop/docs/chats.md#choose-what-return-does).**
In the message box, Return sends your message, and ⇧Return or ⌥Return makes
a new line. ⌘Return still sends. If you want Return to make a new line as
before, choose **Settings → General → Return key**
([#351](https://github.com/umbral-au/axio/pull/351)).

**[A click on Stop](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)
ends the turn at once.** It no longer asks first. After ⌘. Axio still asks,
and pressing it once more stops the turn. As before, a stop that is there
before Axio takes your yes, or goes on without asking, always wins. An edit
that Axio has already begun is still finished
([#365](https://github.com/umbral-au/axio/pull/365)).

**[Settings keep each choice](apps/desktop/docs/settings.md#what-axio-keeps)
as you make it.** You no longer save them yourself. From your first choice
on, your text size, sidebar and pane sizes count in every project
([#366](https://github.com/umbral-au/axio/pull/366)).

### What is new

In [the app for Mac](README.md#axio-desktop-on-a-mac):

- **[Your place in a chat
  stays](apps/desktop/docs/chats.md#keep-your-place)** while a reply
  arrives. **Latest** takes you back to the end, and **New below** says that
  more words have come.
- **Know what is going on.** Axio shows [how full a chat
  is](apps/desktop/docs/chats.md#how-full-is-this-chat), [how long a reply
  has been running](apps/desktop/docs/chats.md#read-a-reply) and [what
  changed beside a
  turn](apps/desktop/docs/chats.md#what-changed-beside-a-turn), such as a
  file that changed since Axio's last edit.
- **[Settings are a page](apps/desktop/docs/settings.md#find-a-setting)**
  with a search. Each row shows its value.
- **[Your newest saved chats](apps/desktop/docs/chats.md#return-to-a-chat)
  are there** when a project opens. You no longer load them first.
- **[Remove a worktree without losing
  work](apps/desktop/docs/worktrees.md#remove-a-worktree).** Axio first
  checks what is saved nowhere else, and the folder goes to the Trash.
- **[Set up new
  worktrees](apps/desktop/docs/worktrees.md#set-up-new-worktrees)** with the
  ignored files and the one command you chose.
- **[Every question opens inside the
  window](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)**, with
  the keyboard on the button that changes nothing.
- **[Buttons say what they
  do](apps/desktop/docs/settings.md#names-and-keys-of-buttons)** and which
  keys do the same, once you rest the pointer on them.

In the command and the app:

- **[A reached spending
  limit](docs/architecture/providers.md#messages-provider)** of an Anthropic
  account is named as one, and Axio doesn't try again by itself.

### Good to know

- Mac files are published only once they are signed and Apple has approved
  them. Linux and Windows files are not signed. Check every download against
  `SHA256SUMS`.
- The app needs Apple silicon and macOS 15 or later. There is no app
  download for Linux or Windows. Spoken replies and voice conversations are
  not in the download.
- **A click that comes too early leaves the keyboard in the conversation.**
  Letters you type then go nowhere. Click the message box to go on writing.
- **A list can close without your choice**, for example when you click **Hide
  sidebar** while it is open, or because Git could not be read. The keyboard
  then goes back to where it was, also to a terminal, where Return runs the
  line that waits. Look where the cursor is before you press Return.
- **A key that you hold down can go on in what comes next.** Return held on a
  row of Commands can write empty lines into an open file. Held Escape can
  close a question and then the commit message behind it. Let go between two
  steps.
- **With a screen reader:** nobody has tried Axio Desktop with VoiceOver or
  Narrator yet. A press on something that lies behind an open list can
  choose a row of that list instead. Close the list first with Escape.
- **If Axio is open twice**, a notification choice in one window replaces
  those you made in the other. Look at all three in Settings after you
  change one.
- When you dictate, let go of the key a moment after your last word.
  Otherwise the end of it can be missing. Before macOS 26, dictation needs a
  speech model of 475 MB, which Axio downloads once after you ask for it.
- Web search costs extra with an API key or uses up your ChatGPT plan. With
  an API key it has not been tried with a real provider yet. On the plan one
  search was tried, without Axio's own tools.
- Pull requests need a signed-in `gh` and a `git push` that asks nothing in
  a terminal. Axio opens one and reads its checks. You merge, close and
  comment on GitHub. The tests use a made-up `gh`. It has not been tried
  with GitHub itself yet.
- Notifications come only while Axio is open. They were only tried with a
  stand-in for the system so far. Nobody has seen macOS's question, a real
  notification or a click on one yet.
- The Windows command passes the automated tests, but nobody has tried it by
  hand yet.
- The app and an `axio-alpha` set up as the README shows keep separate
  settings and chats.
- Nothing updates Axio for you. Commands it runs have no sandbox, so read
  each one before you approve it.
- Requests go to the provider you choose and may cost money.

### Install, update, go back or remove

[Install the alpha](README.md#install-the-alpha) for your computer. It sits
beside any earlier Axio and replaces none. To update from an earlier alpha,
follow the same steps. Your settings, keys and chats stay. [Go back or
remove it](README.md#update-go-back-or-remove) at any time. That section
says what the earlier alphas leave out.

### Every change

In Desktop, unless an entry says otherwise. The keys are those of a Mac. On
Windows and Linux, Return is Enter and ⌘ is Ctrl.

#### Write and send

- [Return sends](apps/desktop/docs/chats.md#choose-what-return-does) from
  the message box, and ⇧Return or ⌥Return makes a new line. On Windows and
  Linux that is Enter, and Shift+Enter or Alt+Enter. To keep the earlier
  way, choose **Settings → General → Return key**. ⌘Return and Ctrl+Enter
  still send ([#351](https://github.com/umbral-au/axio/pull/351)).
- [A click counts only on what was already
  there](apps/desktop/docs/chats.md#click-a-button-that-has-just-appeared).
  If a file closes and **Send** comes under your pointer, the draft stays,
  also if you then press Space or Return. The same holds for the buttons
  that save, replace, archive, decline or remove something. They take a
  click once they have been there for 0.3 seconds. **Send** and **Decline**
  also do nothing if you press and release the right mouse button while you
  hold the left one on them
  ([#371](https://github.com/umbral-au/axio/pull/371)).
- [The click that brings Axio
  back](apps/desktop/docs/chats.md#ask-about-a-project) from another app
  only shows the window. It no longer sends or queues a draft, saves,
  replaces or archives something, removes a picture, restarts a shell, runs
  a row of Commands or lets a turn go on without asking. **Stop**,
  **Decline**, **Interrupt** and a row that stops something still take it.
  On Linux with X11 such a click can still count everywhere
  ([#358](https://github.com/umbral-au/axio/pull/358)).
- A message no longer goes out if the model or [what the chat may
  do](apps/desktop/docs/chats.md#choose-what-the-agent-may-do) changed after
  you sent it, while Axio still checked the model or asked you. Sending
  again ends the send that still waited, even if the second one is refused
  ([#340](https://github.com/umbral-au/axio/pull/340)).
- [Keep typing in the chat](apps/desktop/docs/changes.md#work-beside-a-chat)
  when the window gets too narrow for the file beside it. The file used to
  cover the chat and take the keyboard, so the next letters changed it. Now
  the file makes way and comes back once there is room again. A dictation
  goes on while you resize the window. Opening the sidebar ends the
  recording ([#370](https://github.com/umbral-au/axio/pull/370)).
- [Insert a file path](apps/desktop/docs/chats.md#insert-a-file-path) into
  the prompt while you edit a file, with ⇧⌘M or Ctrl+Shift+M. Before, the
  shortcut did nothing there
  ([#370](https://github.com/umbral-au/axio/pull/370)).
- See [how full a chat is](apps/desktop/docs/chats.md#how-full-is-this-chat)
  below the message box, as the provider reports it, with **High** from 80%
  ([#356](https://github.com/umbral-au/axio/pull/356)).
- The buttons for the [model and the
  reasoning](apps/desktop/docs/chats.md#ask-about-a-project) keep their
  usual width while the words beside them give way, also with larger text.
  [What dictation says](apps/desktop/docs/voice.md#dictate-into-a-prompt)
  under the message box starts where the text in the box does
  ([#342](https://github.com/umbral-au/axio/pull/342),
  [#360](https://github.com/umbral-au/axio/pull/360)).
- When the open chat starts its next queued message, Axio says so. If a chat
  can't be deleted and its follow-ups can't be saved again either, Axio
  tells you how to keep them before you close the window
  ([#367](https://github.com/umbral-au/axio/pull/367)).
- On Linux with X11, a recording with
  [Ctrl+Space](apps/desktop/docs/voice.md#hold-a-key-to-dictate) no longer
  goes on after you let go. That could happen if Ctrl was down before you
  came to the prompt. Axio now asks you to let go and press the keys again.
  On all of Linux, a click elsewhere during a hold no longer makes Axio
  ignore the next one ([#358](https://github.com/umbral-au/axio/pull/358)).

#### Answer a question

- [Every question](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)
  that Axio asks opens inside its window, now also on macOS and Windows. The
  keyboard starts on the button that changes nothing, so a stray Space no
  longer closes Axio over unsaved work, signs you out or removes a key
  ([#341](https://github.com/umbral-au/axio/pull/341)).
- [Approve only what you
  read](apps/desktop/docs/chats.md#choose-what-the-agent-may-do). If a
  question moves under your pointer, because the terminal opens or the text
  gets larger, its buttons wait a moment again. A press that began before
  then no longer answers, also if you hold it while you switch windows.
  Neither does a click during which you press or let go of Space or Return
  ([#364](https://github.com/umbral-au/axio/pull/364)).
- After a click that came too early, the second of a double click, one that
  brought the window to the front or one with another mouse button, the
  keyboard is in the conversation. So the next Return doesn't answer or send
  anything ([#364](https://github.com/umbral-au/axio/pull/364)).
- A double click no longer answers a question that came up under the
  pointer. Any other button than the one that does nothing takes a single
  click, once the question has been on screen for a moment
  ([#311](https://github.com/umbral-au/axio/pull/311)).
- Return or Space right after you come back to the window no longer gives an
  answer that you had moved to before you left. The keyboard goes back to
  the button that does nothing. On Linux with X11, a Tab that you still hold
  from another window no longer moves to an answer. An answer takes a key,
  like a click, once the question has been on screen for a moment. While a
  request waits in the chat, a Tab that you hold down moves the keyboard
  only once ([#345](https://github.com/umbral-au/axio/pull/345)).
- When [a question of the
  agent](apps/desktop/docs/agent-turns.md#answer-what-another-agent-asks)
  goes away while the keyboard is on one of its buttons, or you answer it,
  the next Return no longer sends or changes your draft or an open file
  ([#359](https://github.com/umbral-au/axio/pull/359)).
- The questions about what a chat may do and about web search name the chat.
  An answer counts for that chat only, and Axio says so if nothing changed
  ([#363](https://github.com/umbral-au/axio/pull/363)).
- On Linux with X11, the number pad's Enter no longer answers a question
  when it starts to repeat after you held it from before the question
  opened. That could happen when you had held the other Enter key as well
  and let go of both, one right after the other. If you have set your keys
  to repeat only after 0.7 seconds or later, it still can
  ([#371](https://github.com/umbral-au/axio/pull/371)).
- [Press something behind a question](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)
  with a screen reader in Desktop without answering the question. Such a
  press could choose the answer that lay over it, such as **Discard**. Now
  only a press of the answer itself counts
  ([#371](https://github.com/umbral-au/axio/pull/371)).

#### Lists and the keyboard

- [Press Return
  twice](apps/desktop/docs/chats.md#return-in-a-list-that-just-opened)
  without choosing something you haven't seen. The second press could pick
  the first entry of a list that had just opened, such as the default model,
  or change files right after ⌘Return in the preview of a replacement. In a
  question of the agent, a number could choose an answer the same way. All
  of these now wait 0.7 seconds. ⌘P then Return is as fast as before, and so
  is Return after typing or an arrow key in a list you opened yourself
  ([#368](https://github.com/umbral-au/axio/pull/368)).
- [No key runs or changes something by
  surprise](apps/desktop/docs/terminal.md#shortcuts) when what had the
  keyboard goes away, such as a chat when you hide the sidebar. The keyboard
  used to move into an open file or a large shell, where the next Return
  changed the file or ran the line you had not sent. After a click on **Hide
  sidebar**, **Dismiss** and similar buttons you go on typing where you
  were, and **Dismiss** leaves an open list open
  ([#371](https://github.com/umbral-au/axio/pull/371)).
- [A Return that you still
  hold](apps/desktop/docs/chats.md#choose-what-return-does) no longer picks
  an entry from a list or follows a link in the conversation, so it can't
  send a queued message either. **Make next** in the queue takes a new press
  too ([#351](https://github.com/umbral-au/axio/pull/351)).
- Holding Return to [choose a
  terminal](apps/desktop/docs/terminal.md#terminal-and-shortcuts) in
  Commands no longer runs a line that you pasted there. Let go and press
  Return again to run it
  ([#368](https://github.com/umbral-au/axio/pull/368)).
- A Return right after you open [the search for chats or the field for a
  chat's name](apps/desktop/docs/chats.md#return-to-a-chat) no longer sends
  or changes what stands in the message box
  ([#362](https://github.com/umbral-au/axio/pull/362)).
- [⌃Tab and ⌃⇧Tab](apps/desktop/docs/terminal.md#shortcuts) no longer clear
  a note for an agent or a commit message that you are writing
  ([#369](https://github.com/umbral-au/axio/pull/369)).
- [Names of buttons, with their
  keys](apps/desktop/docs/settings.md#names-and-keys-of-buttons). Rest the
  pointer on a button to see what it does and which keys do the same. On a
  Mac and on Windows the sidebar slides in and out, unless you ask your
  system for less motion
  ([#369](https://github.com/umbral-au/axio/pull/369)).

#### Stop

- A click on
  [**Stop**](apps/desktop/docs/chats.md#choose-what-the-agent-may-do) ends
  the turn at once instead of asking while the agent goes on. After ⌘. or
  Ctrl+. Axio still asks, and pressing it once more stops the turn. What the
  turn has done stays ([#365](https://github.com/umbral-au/axio/pull/365)).
- The shortcut for Stop no longer closes a commit message, a note or a
  chat's name that you are typing
  ([#371](https://github.com/umbral-au/axio/pull/371)).
- If Axio cannot [pass on your
  stop](apps/desktop/docs/agent-turns.md#keep-agents-working-after-you-quit),
  for example because the disk is full, it says that the turn is still
  running instead of **Stopping**. The question stays, and **Stop** works
  again. Until then Axio answers nothing for you, not even in a turn that
  works without asking. If several turns go on this way, one line names them
  all. When you close Axio, it stays open the first time, and after that
  lets you close anyway
  ([#354](https://github.com/umbral-au/axio/pull/354)).
- When you stop a turn just after you allowed its action in another window,
  Axio no longer says **Not run**. It says that the action [may have partly
  run](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)
  ([#354](https://github.com/umbral-au/axio/pull/354)).

#### Settings

- Axio [keeps each setting](apps/desktop/docs/settings.md#what-axio-keeps)
  as you choose it. A project no longer brings back its own text size,
  sidebar and pane sizes once you have made a choice. **Reset settings…**
  replaces the two rows for saving and clearing, and asks first
  ([#366](https://github.com/umbral-au/axio/pull/366)).
- [Settings](apps/desktop/docs/settings.md#find-a-setting) opens as a page.
  Search across sections, see each value and press Escape to return to your
  chat. Commands still changes text size, the sidebar and line wrapping
  directly ([#356](https://github.com/umbral-au/axio/pull/356)).
- Settings stays open after a choice. Choosing or cancelling in a list or
  question leads back to the same row with its value. Only **Resume** leaves
  it ([#363](https://github.com/umbral-au/axio/pull/363)).

#### Saved chats and projects

- Each project opens with its open chats, pins, chats you left open and the
  five newest other [saved
  chats](apps/desktop/docs/chats.md#return-to-a-chat). Choose **Show more**
  to see the full page until you close the project. **Refresh history**
  picks up chats started in the terminal
  ([#343](https://github.com/umbral-au/axio/pull/343)).
- [New chat](apps/desktop/docs/chats.md#return-to-a-chat) reuses an
  untouched chat in the same folder, so repeated presses no longer add empty
  rows ([#347](https://github.com/umbral-au/axio/pull/347)).
- A chat that is opened again no longer hides or repeats a message when the
  same question was asked twice
  ([#349](https://github.com/umbral-au/axio/pull/349)).
- A chat that Axio could not read when it [opened your projects
  again](apps/desktop/docs/recovery.md#open-where-you-left-off) is in the
  list of chats. Before, it was missing there, even after a refresh.
  Projects that you remove no longer open again if Axio crashes right after
  ([#362](https://github.com/umbral-au/axio/pull/362)).
- [See the text on disk](apps/desktop/docs/changes.md#work-beside-a-chat)
  after you close a project. The file of the project that shows next could
  still have its old text if another program had changed it meanwhile
  ([#370](https://github.com/umbral-au/axio/pull/370)).
- A saved chat with a single turn says **1 turn**, no longer "1 turns"
  ([#342](https://github.com/umbral-au/axio/pull/342)).

#### Worktrees

- [Remove a worktree without losing
  work](apps/desktop/docs/worktrees.md#remove-a-worktree). Axio first checks
  whether every file and commit in it is saved elsewhere, and names what is
  not. The folder goes to the Trash, and the branch stays. If you put the
  folder back, Axio shows the command that makes it a worktree again. Not on
  Windows yet ([#311](https://github.com/umbral-au/axio/pull/311)).
- [Remove the record of a missing
  worktree](apps/desktop/docs/worktrees.md#remove-the-record-of-a-missing-worktree).
  **Switch worktree** now lists a worktree whose folder is gone. Axio says
  which commits, staged changes and settings only Git's record still holds,
  and asks before it removes the record. The branch stays. Not on Windows
  yet ([#311](https://github.com/umbral-au/axio/pull/311)).
- [Set up new
  worktrees](apps/desktop/docs/worktrees.md#set-up-new-worktrees). Choose
  ignored files to copy and one command to run, once per project. The agent
  starts when that has worked and the folder is still the one you agreed to.
  If Axio closes in between, the list marks the worktree with **Set-up not
  finished**. Commands don't run on Windows yet
  ([#311](https://github.com/umbral-au/axio/pull/311)).
- [Send in a new
  worktree](apps/desktop/docs/worktrees.md#send-a-prompt-in-a-new-worktree)
  keeps chats you named, pinned or set up in the destination folder
  ([#352](https://github.com/umbral-au/axio/pull/352)).

#### Read a reply

- [Keep your place](apps/desktop/docs/chats.md#keep-your-place) when you
  scroll up or select words in a reply that is still arriving. Your question
  stays in view while the first lines of the reply come. Words you select
  while a saved page or file preview loads stay selected
  ([#339](https://github.com/umbral-au/axio/pull/339),
  [#348](https://github.com/umbral-au/axio/pull/348)).
- Choose [**Latest**](apps/desktop/docs/chats.md#keep-your-place) to return
  to the end of a chat. **New below** tells you when more words arrive
  ([#342](https://github.com/umbral-au/axio/pull/342)).
- The text no longer moves when a confirmation appears or clears. **Copied**
  appears at the link you pressed
  ([#348](https://github.com/umbral-au/axio/pull/348)).
- See [how long a reply has been
  running](apps/desktop/docs/chats.md#read-a-reply), and **Thinking** at the
  end when the words pause
  ([#348](https://github.com/umbral-au/axio/pull/348)).
- See [what changed beside a
  turn](apps/desktop/docs/chats.md#what-changed-beside-a-turn): files that
  changed since Axio's last edit, the `AGENTS.md` files it follows, what a
  summary of earlier messages did and what the whole chat has cost
  ([#360](https://github.com/umbral-au/axio/pull/360)).
- [Tables in replies](apps/desktop/docs/chats.md#read-a-reply) line up their
  columns and keep emphasis and links inside cells
  ([#352](https://github.com/umbral-au/axio/pull/352)).

#### Turns of other agents

- Preparation only: you can't choose Codex or Claude Code for a chat, and
  there is nothing to switch on. Axio has more of the inner parts that such
  a turn would need, such as [showing its
  steps](apps/desktop/docs/agent-turns.md#read-a-turn-of-another-agent) and
  answering its questions. If you installed one of the two, `axio agents
  --json` tells you in a terminal whether Axio finds it outside your project
  and whether you are signed in to it. It starts no conversation
  ([#334](https://github.com/umbral-au/axio/pull/334),
  [#336](https://github.com/umbral-au/axio/pull/336),
  [#346](https://github.com/umbral-au/axio/pull/346),
  [#350](https://github.com/umbral-au/axio/pull/350),
  [#352](https://github.com/umbral-au/axio/pull/352),
  [#355](https://github.com/umbral-au/axio/pull/355),
  [#361](https://github.com/umbral-au/axio/pull/361),
  [#367](https://github.com/umbral-au/axio/pull/367)).

#### The command

- The last line of `axio --json` has a new field, `items`: how many items
  the turn had. A script that read fewer knows that it missed one. The
  fields that were there before stay as they were
  ([#349](https://github.com/umbral-au/axio/pull/349)).
- [A reached spending
  limit](docs/architecture/providers.md#messages-provider) of an Anthropic
  account is no longer taken for a rate limit. Axio says so and sends
  nothing again by itself, also in Desktop
  ([#342](https://github.com/umbral-au/axio/pull/342)).

#### Building from source

- The source of [Axio Desktop](apps/desktop/README.md#build-and-open) is now
  in `apps/desktop` instead of `desktop`. Run `./apps/desktop/fetch.sh` and
  `./apps/desktop/build.sh`. The command still builds from the root of the
  repository ([#318](https://github.com/umbral-au/axio/pull/318)).

## 0.1.0-alpha.3 (30 December 2026)

Axio is a coding agent. You ask for a change in plain words, and it reads
your project, proposes edits and runs commands. By default it asks you
before each edit or command. It needs a model: your ChatGPT plan, an API
key, or a server on your own machine. This is an early alpha for people
who like to try things.

### Breaking

- [Building Axio Desktop](apps/desktop/README.md#build-and-open) needs CMake, on
  a Mac the macOS 26 SDK and on Linux the ALSA development package. An app
  you build runs on macOS 14.2 or later. The download still needs macOS 15
  ([#244](https://github.com/umbral-au/axio/pull/244)).

### If you use the app from `0.1.0-alpha.2`

**Update, because Stop could come too late.** If you pressed **Stop** just
after you had allowed something, the action could still run. That happened
if both came within about a tenth of a second, and on a busy computer the
time could be longer. A chat that works without asking could also still
start one more action as you stopped it. Axio then ended a command it had
begun, but an edit stayed in your file. `0.1.0-alpha.2` has this fault. Now
a stop that is there before Axio takes your yes, or goes on without asking,
always wins, and the chat shows the action as skipped. An edit that Axio
has already begun is still finished, and the chat shows it as done
([#302](https://github.com/umbral-au/axio/pull/302)).

### What is new

In [the app for Mac](README.md#axio-desktop-on-a-mac):

- **[Speak instead of typing](apps/desktop/docs/voice.md#hold-a-key-to-dictate).**
  Hold right Option, speak and let go. Your Mac recognises the speech
  itself, in English.
- **[Send pictures](apps/desktop/docs/chats.md#send-pictures)** with a question. Axio
  removes the place where a photo was taken.
- **[Get a notification](apps/desktop/docs/notifications.md#get-a-notification-when-an-agent-needs-you)**
  when an agent needs you, fails or is done. All three are off until you
  switch them on.
- **[Activity is a page](apps/desktop/docs/agent-turns.md#check-on-a-running-turn)** in place
  of the chat (⇧⌘A), with the chats that need you first.
- **[Let a chat search the web](apps/desktop/docs/chats.md#let-a-chat-search-the-web)**
  through your model's provider. It is off until you switch it on for a chat.
- **Connect a model without a terminal.** [Sign in with
  ChatGPT](apps/desktop/docs/settings.md#sign-in-with-chatgpt) or [save an API
  key](apps/desktop/docs/settings.md#save-a-providers-key) in the app.
- **[One state for each chat](apps/desktop/docs/agent-turns.md#check-on-a-running-turn)**, with
  the same word and mark in the sidebar, in Activity and in Commands.
- **[Several worktrees under one project](apps/desktop/docs/worktrees.md#one-project-with-several-worktrees)**,
  each with its own chat at work.
- **[Allow one command in one chat](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)**
  and stop being asked for it.
- **[Open a pull request](apps/desktop/docs/changes.md#push-and-open-a-pull-request)**
  from the app and follow its checks, through your own `gh`. Axio shows what
  would leave your computer and asks before it sends anything.
- **[Delete a chat for good](apps/desktop/docs/chats.md#delete-a-chat).** The names,
  pins and archive choices of the others now stay after a restart.

In the command:

- **It runs on older Linux systems**, such as [Ubuntu 22.04 and Debian
  12](README.md#install-the-alpha).
- **[Delete a session](README.md#sessions)** with `axio sessions delete ID`.

### Good to know

- Mac files are published only once they are signed and Apple has approved
  them. Linux and Windows files are not signed. Check every download
  against `SHA256SUMS`.
- The app needs Apple silicon and macOS 15 or later. There is no app
  download for Linux or Windows. Spoken replies and voice conversations are
  not in the download.
- Before macOS 26, dictation needs a speech model of 475 MB, which Axio
  downloads once after you ask for it.
- Web search costs extra with an API key or uses up your ChatGPT plan. With
  an API key it has not been tried with a real provider yet. On the plan one
  search was tried, without Axio's own tools.
- Pull requests need a signed-in `gh` and a `git push` that asks nothing in a
  terminal. Axio opens one and reads its checks. You merge, close and comment
  on GitHub. The tests use a made-up `gh`. It has not been tried with GitHub
  itself yet.
- Notifications come only while Axio is open. They were only tried with a
  stand-in for the system so far. Nobody has seen macOS's question, a real
  notification or a click on one yet.
- The Windows command passes the automated tests, but nobody has tried it
  by hand yet.
- The app and an `axio-alpha` set up as the README shows keep separate
  settings and chats.
- Nothing updates Axio for you. Commands it runs have no sandbox, so read
  each one before you approve it.
- Requests go to the provider you choose and may cost money.

### Install, update, go back or remove

[Install the alpha](README.md#install-the-alpha) for your computer. It sits
beside any earlier Axio and replaces none. To update from an earlier alpha,
follow the same steps. Your settings, keys and chats stay.
[Go back or remove it](README.md#update-go-back-or-remove) at any time. That
section says what the earlier alphas leave out.

### Every change

#### Added

- [Hold a key to dictate](apps/desktop/docs/voice.md#hold-a-key-to-dictate) into the
  prompt or the scratchpad in Desktop. Hold right Option on a Mac, right
  Ctrl on Windows or Ctrl+Space on Linux, speak and let go. Your device
  recognises the speech. There is no account, no service and nothing to set
  up. If the draft changed before the words arrive, Axio keeps them for you
  to copy. Not tried with a microphone on Windows and Linux yet
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Get the speech model](apps/desktop/docs/voice.md#get-the-speech-model) with one
  click. Axio downloads its 475 MB once, checks them and keeps them on your
  device until you remove them in Settings. A Mac with macOS 26 can dictate
  without it. The model is by NVIDIA and recognises English
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Dictated words fit your draft](apps/desktop/docs/voice.md#how-dictated-words-are-written).
  Axio leaves out "um", adds spaces and capitals to match the text around
  the cursor and writes marks you say by name. "Scratch that" takes back
  the last part. Choose Australian, British or American spelling, list
  names to write your way, or switch to commands and code
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Send pictures](apps/desktop/docs/chats.md#send-pictures) with a question in
  Desktop. Paste, drop or choose up to five. Each one waits above the
  prompt with its size and a button to remove it. Axio makes a large one
  smaller and leaves out where a photo was taken. A model that isn't
  known to read pictures gets nothing. They stay with the chat, and
  export names them with their size
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Get a notification when an agent needs you](apps/desktop/docs/notifications.md#get-a-notification-when-an-agent-needs-you),
  fails or is done while you look elsewhere. Choose each in Desktop's
  Settings. All three are off at first. A notification never names a chat
  or a file and never quotes an agent, and a click on it opens the chat.
  Works on macOS and Linux, not yet on Windows
  ([#313](https://github.com/umbral-au/axio/pull/313)).
- [Let a chat search the web](apps/desktop/docs/chats.md#let-a-chat-search-the-web)
  in Desktop with an OpenAI or Anthropic API key. It is off until you
  switch it on for one chat. The provider runs the search, at most 5 times
  for each message, and each search costs extra. The chat shows the words
  of every search and links the pages it found. A chat that works without
  asking cannot search, and while search is on Axio asks before every
  command. Not tried with a real provider yet
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Let a chat search the web with your ChatGPT plan](apps/desktop/docs/chats.md#let-a-chat-search-the-web).
  It follows the same rules as with an API key and uses up your plan. Axio
  allows it only for models that OpenAI's documentation lists for web
  search. If the model starts a sixth search for one message, Axio ends the
  reply and says why. Not tried together with Axio's own tools on a real
  plan yet
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Push your branch and open a pull request](apps/desktop/docs/changes.md#push-and-open-a-pull-request)
  from Changes in Desktop. Axio shows what would leave your computer and
  asks before anything goes. Merging stays on GitHub
  ([#310](https://github.com/umbral-au/axio/pull/310)).
- [Follow the pull request](apps/desktop/docs/changes.md#see-a-pull-request) of your
  branch in Changes, through your own signed-in `gh`. Axio shows its checks,
  names the failed ones and says what blocks the merge. After your first
  click it reads again on its own, at most once a minute and only while its
  window is in front ([#255](https://github.com/umbral-au/axio/pull/255),
  [#310](https://github.com/umbral-au/axio/pull/310)).
- [One heading for a project and its worktrees](apps/desktop/docs/worktrees.md#one-project-with-several-worktrees)
  in Desktop. Each chat that works in a worktree shows its branch, and
  several can work at once in their own folders. Closing the project
  closes its worktrees after one question. Folders and branches stay on
  disk ([#251](https://github.com/umbral-au/axio/pull/251)).
- [Sign in with ChatGPT](apps/desktop/docs/settings.md#sign-in-with-chatgpt) in Desktop
  without a terminal. **Open browser** starts it, and Axio then opens the
  model list. The list says which models use your ChatGPT plan and which
  need an API key, and what you can use at once comes first. Sending
  without a model opens the list and keeps your draft
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Save a provider's key](apps/desktop/docs/settings.md#save-a-providers-key) in
  Desktop without a terminal. Copy it and choose **Save from clipboard**.
  Axio also asks when you send to a model whose key is missing. The key
  goes where `axio auth set` keeps it and is never shown
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Keep the last model you chose](apps/desktop/docs/chats.md#ask-about-a-project) in
  Desktop. The next project you open and the next start of Axio begin with
  it. Axio also tells you when a folder you open is not in Git, because
  nothing there can bring back what a command changes
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Allow a command in one chat](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)
  in Desktop. **Allow in chat…** shows the whole command and then stops
  asking when the agent wants exactly the same one in that chat. Your deny
  rules still apply, file changes still ask, and it ends with the chat
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Delete a chat for good](apps/desktop/docs/chats.md#delete-a-chat) in Desktop, or
  a session with [`axio sessions delete ID`](README.md#sessions). Axio
  first shows what goes with it, such as pictures and saved command
  output, and names the files in which it can no longer undo a change.
  What another chat uses stays, and so do your project files
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Find your chats as you left them](apps/desktop/docs/recovery.md#open-where-you-left-off)
  in Desktop. The names, pins and archive choices you give chats now stay
  after a restart without a setting. **Open where I left off…** also lists
  the other chats you had open, with how each ended and what you have not
  read. If closing would lose drafts or edits, **Keep and quit** turns it
  on and copies them first
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- Preparation only: nothing in Axio starts a chat with another coding agent
  yet, so there is nothing to switch on. Axio would keep such a chat apart
  from its own. It lists, searches, exports and deletes one like any other,
  but never goes on with it under its own model
  ([#256](https://github.com/umbral-au/axio/pull/256)).
- Preparation only: Axio has the inner part that will run a turn of Claude
  Code or Codex, if you installed it and signed in to it. Neither the app
  nor a command offers this yet. If Axio closes unexpectedly, a turn that
  works without asking is stopped, and what it changed stays
  ([#271](https://github.com/umbral-au/axio/pull/271)).

#### Changed

- [Activity](apps/desktop/docs/agent-turns.md#check-on-a-running-turn) now opens as a page
  in place of the chat (⇧⌘A), with one list in groups: **Needs you**,
  **Can't tell**, **Failed**, **Running**, **Waiting** and **Done**. Closing
  it brings back the chat, its draft and its panes as they were. Search and
  filters are one step away with **Search…** or ⌘F
  ([#313](https://github.com/umbral-au/axio/pull/313)).
- [Every chat has one state](apps/desktop/docs/agent-turns.md#check-on-a-running-turn), with
  the same word, mark and colour in the sidebar, in Activity and in Commands.
  If several are true, the most urgent one shows. A failure keeps its mark
  until you have seen it. A turn that Axio can't read says **Can't tell** and
  no longer counts as running or done
  ([#308](https://github.com/umbral-au/axio/pull/308)).
- The Linux download of the command also [runs on Ubuntu 22.04 and Debian
  12](README.md#install-the-alpha). It needs glibc 2.35 or later instead of
  2.39 ([#306](https://github.com/umbral-au/axio/pull/306)).
- Pull requests check only what they can break: the command, Axio Desktop
  or both. The check `gate` sums up the result. Everything runs after the
  merge ([#269](https://github.com/umbral-au/axio/pull/269)).

#### Fixed

- [Pressing Stop](apps/desktop/docs/chats.md#choose-what-the-agent-may-do) now also
  wins over a yes that comes at the same moment. Until now an action could
  still run if both came within about a tenth of a second, also when a turn
  that works without asking gave the yes itself. The chat then shows the
  action as skipped
  ([#302](https://github.com/umbral-au/axio/pull/302)).
- Axio no longer deletes a turn's folder or says that the turn ended
  when it can't check whether its agent still works. You can still stop
  the turn or quit. [`axio runs`](README.md#sessions) lists it
  as `unknown`
  ([#252](https://github.com/umbral-au/axio/pull/252)).
- The questions in Desktop that delete a chat, a file or your edits, and
  the one that lets a chat search the web, open with the keyboard on the
  button that does nothing. In the Mac's own dialog, Space pressed the
  other one ([#244](https://github.com/umbral-au/axio/pull/244)). So do
  those that remove a project, its recovery copies or a queued message
  ([#251](https://github.com/umbral-au/axio/pull/251)).
- Smaller things that got in the way in [Desktop](apps/desktop/README.md)
  ([#244](https://github.com/umbral-au/axio/pull/244)):
  - ⌘Return or Ctrl+Enter queues your next prompt while the chat works.
  - A click anywhere in the prompt box puts the cursor in it, and so does
    choosing what a chat may do.
  - A message no longer moves the prompt and its buttons, so a second click
    does not land on **Stop**.
  - Blue and red buttons keep their colour under the mouse.
  - A blocked step tells you why instead of telling the model what to do.
    In a **Read only** chat it offers to change that.
  - What a chat may do has the same three names everywhere.
  - Files and Changes open at half of the space instead of 400 pixels. The
    end of the chat stays in view when they open and when your prompt grows.
  - A file you open in Changes starts where you clicked it. After a long
    file above it had closed, it could start far down or at its end.
  - Commands finds open and recent projects, chats and every setting by name.
  - The header names the project, and the model's button drops the provider
    so that the model's own name fits.
- Desktop stays behind the window you work in when macOS opens it in the
  background, for example with `open -g`. Not tried by hand yet
  ([#274](https://github.com/umbral-au/axio/pull/274)).
- Axio no longer signals a command's old process group once everything
  in it has ended
  ([#254](https://github.com/umbral-au/axio/pull/254)).
- The agent can [make large file changes](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)
  in Desktop. Every change with more than 32 KiB of diff was refused, even
  with **Work without asking**, where length no longer matters. **Review
  actions** shows up to 1 MiB in full and asks the agent for smaller parts
  beyond that. A change refused for its length or for characters that do
  not show now says which
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- Only one turn from Desktop at a time changes files in a folder, also
  across windows and after a window closed. Turns that only read share
  it. If the folder is taken, the new turn says so and sends nothing
  ([#253](https://github.com/umbral-au/axio/pull/253),
  [#273](https://github.com/umbral-au/axio/pull/273)).
- [A long file shows only what changed](apps/desktop/docs/changes.md#work-beside-a-chat)
  in Desktop. A file of more than about 1,400 lines with changes in
  several places appeared as one removed and one added block with almost
  every line in it. Changes, History, comparing with a branch and the
  editor's own review now find the unchanged lines and count like Git
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [Stage and commit a change of any length](apps/desktop/docs/changes.md#stage-and-commit)
  in Desktop, as long as you can page through all of it. A change of more
  than 400 lines had no **Stage file…** button and could not be committed.
  Where a file still cannot be staged or committed, such as one with a
  line too long to show whole, Changes says why and names the file
  ([#244](https://github.com/umbral-au/axio/pull/244)).
- [A queued follow-up](apps/desktop/docs/queues.md#queue-follow-ups) stays in the queue
  until its turn's own folder has it, so a crash in between no longer
  loses it. If the engine doesn't start, the message goes back first. After
  a crash at that moment it can show in Activity as a turn that could not
  start. Axio never sends it again by itself
  ([#249](https://github.com/umbral-au/axio/pull/249)).
- The prompt box in Desktop stays where it is when a message appears or
  goes, also in a low window with the terminal open. With an error and a
  notice at once it moved down a little, and back when one of them went. In
  a very low window the terminal still gives way
  ([#276](https://github.com/umbral-au/axio/pull/276)).

## 0.1.0-alpha.2 (30 December 2026)

Axio is a coding agent. You ask for a change in plain words, and it reads
your project, proposes edits and runs commands. By default it asks you
before each edit or command. It needs a model: your ChatGPT plan, an API
key, or a server on your own machine. This is an early alpha for people
who like to try things.

### Breaking

- Axio now reserves the name `chatgpt` for ChatGPT plan access. If you
  defined your own endpoint with that name, Axio refuses its models until
  you rename it in `user-settings.json` and use the new name in `model`.
  Your chats stay ([#115](https://github.com/umbral-au/axio/pull/115)).

### What is new

- **[An app for Mac](README.md#axio-desktop-on-a-mac).** Ask, review
  edits, read changes, edit files and use a terminal in one window. Agents
  can [keep working after you quit it](apps/desktop/docs/agent-turns.md#keep-agents-working-after-you-quit).
- **[Sign in with ChatGPT](README.md#sign-in-with-chatgpt)** to use your
  plan instead of an API key.
- **More in the terminal.** Add a message while Axio works, read the whole
  diff before you approve it, find an earlier chat and choose a theme.
- **Safer projects.** A project's own ask and deny rules apply before you
  trust its folder.

### Good to know

- Mac files are published only once they are signed and Apple has approved
  them. Linux and Windows files are not signed. Check every download
  against `SHA256SUMS`.
- The app needs Apple silicon and macOS 15 or later. There is no app
  download for Linux or Windows, and no voice in this one.
- The Windows command passes the automated tests, but nobody has tried it
  by hand yet.
- The app and an `axio-alpha` set up as the README shows keep separate
  settings and chats.
- Nothing updates Axio for you. Commands it runs have no sandbox, so read
  each one before you approve it.
- Requests go to the provider you choose and may cost money.

### Install, update, go back or remove

[Install the alpha](README.md#install-the-alpha) for your computer. It sits
beside any earlier Axio and replaces none. To update from
`0.1.0-alpha.1`, follow the same steps. Your settings, keys and chats stay.
[Go back or remove it](README.md#update-go-back-or-remove) at any time.
After going back, `0.1.0-alpha.1` leaves out messages you sent while Axio
was working. They return when you update again.

### Every change

#### Added

- [Axio Desktop for Mac](README.md#axio-desktop-on-a-mac) as a download
  with the matching `axio` inside. It needs Apple silicon and macOS 15 or
  later, and installs as Axio Alpha beside any earlier Axio app. Mac
  files are published only once they are signed and Apple has approved
  them.
  ([#242](https://github.com/umbral-au/axio/pull/242))
- [Third-party notices](docs/alpha.md#licences) in every download. The new
  `THIRD-PARTY-NOTICES.txt` lists the open-source software inside, with
  each licence and a link to the source.
  ([#242](https://github.com/umbral-au/axio/pull/242))
- [Keep agents working after you quit](apps/desktop/docs/agent-turns.md#keep-agents-working-after-you-quit)
  Desktop. Axio lists the agents at work and asks whether to keep them
  working, stop them or cancel. The next launch lists what finished, what
  stopped and what waits for your answer. A question is never approved
  because nobody answered, and a crash does not count as your choice.
  Not tried by hand on Windows yet.
  ([#240](https://github.com/umbral-au/axio/pull/240))
- [See everything an agent changed](apps/desktop/docs/changes.md#work-beside-a-chat)
  in one list in Desktop. **All changes** opens first and shows new files
  beside changed and deleted ones. It follows an agent's work by itself
  and keeps the patch you are reading in place. The green tick appears
  only when nothing changed, and changes left out of the list are counted.
  ([#241](https://github.com/umbral-au/axio/pull/241))
- [Follow an agent's work in order](apps/desktop/docs/chats.md#read-a-reply) in
  Desktop. A running or finished turn shows its text, steps and command
  output in the order they arrived, one line per step. Long runs of reads
  and searches share a line, and output stays folded unless the command
  failed. The chat says when a turn had more than the 128 steps it shows.
  ([#241](https://github.com/umbral-au/axio/pull/241))
- [See why a command failed](apps/desktop/docs/chats.md#what-is-hidden-in-output)
  in Desktop. Output keeps its indentation, ordinary paths, commits and
  test names, and shows its first and last lines with **Show all** for
  the rest. Likely secrets stay hidden, now also whole private keys.
  ([#241](https://github.com/umbral-au/axio/pull/241))
- `axio runs` lists the turns that Axio Desktop started and that still work
  or wait for you, also after you closed it. `axio runs stop ID` ends one.
  It shows no prompt, command or file name.
  ([#240](https://github.com/umbral-au/axio/pull/240))
- Approve a short command or change in Desktop with one click. Its whole
  text shows above **Run once** or **Apply once**, in the chat. A longer
  one, or a command that may run more than one, still opens in full first
  and says why. Such a command then asks twice.
  ([#241](https://github.com/umbral-au/axio/pull/241))
- [Open where you left off](apps/desktop/docs/recovery.md#open-where-you-left-off) in
  Desktop. Choose it once and each launch returns to your open projects
  with their saved chat, tabs, layout and unsent drafts. It is off until
  you choose it, and Settings can turn it off and delete the copies.
  ([#235](https://github.com/umbral-au/axio/pull/235))
- [Send a prompt in a new worktree](apps/desktop/docs/worktrees.md#send-a-prompt-in-a-new-worktree)
  from Desktop. One review shows the suggested branch, starting commit,
  folder and what the agent may do. The prompt stays in its chat until
  the agent starts.
  ([#233](https://github.com/umbral-au/axio/pull/233))
- [Queued messages now send themselves](apps/desktop/docs/queues.md#queue-follow-ups)
  in Desktop when the current turn finishes, one at a time and in order.
  The queue pauses if a turn fails, you stop it or an action is refused.
  Choose Send next to go on.
  ([#232](https://github.com/umbral-au/axio/pull/232))
- [Use your installed tools](apps/desktop/docs/settings.md#find-your-developer-tools)
  in Desktop, even when you open it from Finder or a launcher. Agent
  commands and Git hooks get the PATH your own shell sets. The macOS and
  Linux terminal now
  [loads your shell startup files](apps/desktop/docs/terminal.md#terminal-and-shortcuts)
  and can use your SSH agent. Turn that off in Settings for the earlier
  clean shell.
  ([#231](https://github.com/umbral-au/axio/pull/231))
- [Let an agent work without asking](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)
  in Desktop. Choose it once and later prompts in that folder send
  straight away. Deny rules still apply, and Axio stops for you before it
  changes a file with unsaved edits.
  ([#230](https://github.com/umbral-au/axio/pull/230))
- [Read long patches in pages](apps/desktop/docs/changes.md#work-beside-a-chat) in
  Desktop. Comment on any page and keep your place after a refresh.
  ([#229](https://github.com/umbral-au/axio/pull/229))
- [Review a past commit](apps/desktop/docs/changes.md#review-a-commit) in Desktop.
  Search by title, date or ID and add a patch or line to a draft.
  ([#228](https://github.com/umbral-au/axio/pull/228))
- [Drop project files into the prompt](apps/desktop/docs/chats.md#insert-a-file-path)
  to insert their relative paths. Undo removes the whole group in one step.
  ([#227](https://github.com/umbral-au/axio/pull/227))
- [Review one turn’s file edits](apps/desktop/docs/chats.md#review-this-turn) in
  Desktop. Check the diff and confirm before restoring earlier contents
  or deleting files the turn created. ([#226](https://github.com/umbral-au/axio/pull/226))
- [Name terminal tabs and view two shells side by side](apps/desktop/docs/terminal.md#terminal-and-shortcuts).
  Click to switch input or scroll either side without switching.
  ([#225](https://github.com/umbral-au/axio/pull/225))
- [Stage or unstage a file](apps/desktop/docs/changes.md#stage-and-commit) in Desktop.
  Review the branch, author, message and files before committing locally.
  ([#224](https://github.com/umbral-au/axio/pull/224))
- [Start a task in a new worktree](apps/desktop/docs/worktrees.md#start-a-task-in-a-worktree)
  from a local branch or the current commit. Review the starting commit
  and folder before creation. Use **Compare with branch** to see tracked
  changes since the branches split. ([#223](https://github.com/umbral-au/axio/pull/223))
- Search saved questions and replies together with **Include saved
  replies** in Desktop or `axio sessions --search-in messages` with a
  search phrase. See who said it and open the matching page.
  ([#222](https://github.com/umbral-au/axio/pull/222))
- Decline an agent action with a one-time note in Desktop. Review the
  note before sending it to the provider. Later actions still need
  their own decisions. ([#222](https://github.com/umbral-au/axio/pull/222))
- [Switch Git worktrees](apps/desktop/docs/worktrees.md#switch-worktrees) with
  ⇧⌘X or Ctrl+Shift+X. Keep edits, drafts and terminals in each project.
  ([#221](https://github.com/umbral-au/axio/pull/221))
- [Open up to four terminals](apps/desktop/docs/terminal.md#terminal-and-shortcuts)
  per project. Switch tabs without stopping a job and confirm before
  closing a running shell.
  ([#221](https://github.com/umbral-au/axio/pull/221))
- [Quote a changed line](apps/desktop/docs/changes.md#work-beside-a-chat) in a
  draft with its file and line number. Undo or add a question before sending.
  ([#221](https://github.com/umbral-au/axio/pull/221))
- [See which chats need attention](apps/desktop/docs/agent-turns.md#check-on-a-running-turn)
  in the window title and sidebar. Filter failed turns in Activity and
  silence background signals in Settings.
  ([#221](https://github.com/umbral-au/axio/pull/221))
- [Open a terminal location](apps/desktop/docs/terminal.md#open-a-location-from-terminal-output)
  with ⌘-click on macOS or Ctrl-click on Windows and Linux. Jump to
  the file and line, then use Back to return to your previous edit.
  ([#221](https://github.com/umbral-au/axio/pull/221))
- [Go to a symbol](apps/desktop/docs/editor.md#go-to-a-symbol) in the open file
  with ⌘R or Ctrl+R. Search declarations and Markdown headings in
  unsaved edits, choose a line and use Back to return to your selection.
  ([#221](https://github.com/umbral-au/axio/pull/221))
- [Preview replacements across files](apps/desktop/docs/search.md#replace-across-files)
  in Desktop project search. Choose which files to edit, check the count
  and apply to unsaved tabs. Undo in one file or reverse the latest batch.
  The macOS editor now preserves a leading UTF-8 byte order mark so
  Find and Replace use the correct positions.
  ([#220](https://github.com/umbral-au/axio/pull/220))
- [Move, duplicate or comment lines](apps/desktop/docs/editor.md#edit-whole-lines)
  in the Desktop editor. Undo and Redo restore the selection. Tab and
  Return now respect the local line endings in the portable editor.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- [Narrow Desktop searches](apps/desktop/docs/search.md#narrow-a-search) by case
  or whole words in files, reviews and project results. Replace all
  uses the same filters. Undo restores the previous editor selection.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- [Move an unsent or recovered draft](apps/desktop/docs/chats.md#move-a-draft-to-another-chat)
  into an empty prompt in another chat in the same project. Keep the
  cursor and undo history without sending anything.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- [Insert a file path](apps/desktop/docs/chats.md#insert-a-file-path) in a project
  prompt with **@**, ⇧⌘M or Ctrl+Shift+M. Complete a prefix such as
  `@main:42` without attaching the file or sending the draft.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- [Open a selected terminal location](apps/desktop/docs/terminal.md#open-a-location-from-terminal-output)
  in the editor with ⇧⌘K or Ctrl+Shift+K. Jump from a compiler error
  to the line in your current edits and use Back to return.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- [Add selected terminal output to a Desktop draft](apps/desktop/docs/terminal.md#add-terminal-output-to-a-draft)
  from the live shell or a Find snapshot. Use ⇧⌘J or Ctrl+Shift+J to
  insert the text without changing the clipboard. Undo removes it in
  one step.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- [Remove a queued follow-up](apps/desktop/docs/queues.md#queue-follow-ups) after
  confirmation, queue a draft before retrying a turn, and refresh a
  restored chat. Find files by word initials in Quick Open. Interrupt a
  hands-free reply from the keyboard. Save or discard edits when closing
  a tab.
  ([#218](https://github.com/umbral-au/axio/pull/218))
- [Close and resume Desktop projects](apps/desktop/docs/recovery.md#resume-a-project)
  while keeping recovery copies. Save presentation preferences for new
  windows and opt into [follow-up recovery](apps/desktop/docs/queues.md#queue-follow-ups)
  separately from drafts.
  ([#217](https://github.com/umbral-au/axio/pull/217))
- Create folders, move or rename files with their unsaved edits and
  delete a clean file after confirmation. Recreate a missing file or
  discard its tab.
  ([#217](https://github.com/umbral-au/axio/pull/217))
- Choose the model and reasoning for each Desktop chat. See retries,
  compaction, usage and estimated costs when reported.
  ([#217](https://github.com/umbral-au/axio/pull/217))
- [Build Desktop with local voice controls](apps/desktop/docs/voice.md#local-voice-in-the-regular-app)
  and switch back to the agent composer. Create a local development
  archive with the matching CLI and sample project.
  ([#217](https://github.com/umbral-au/axio/pull/217))
- [Expand multiple folders in Desktop](apps/desktop/docs/editor.md#browse-files).
  Navigate with the arrow keys, start a file in the focused folder
  and reveal the active file when you return to Files. Use Quick Open
  to switch back to the previous tab. Keep your selection when a scan
  finishes. [Resume a project search](apps/desktop/docs/search.md#find-in-project)
  or use F4 and Shift+F4 to visit matching lines across files.
  Jump to a line or column from the editor and use Back and Forward
  to return to previous selections. Tabs distinguish files with the
  same name by their parent folders. Search selected text in a file
  or review with ⌘E or Ctrl+E. Desktop refreshes clean files after
  external changes and preserves unsaved edits on conflict. File
  actions fit narrow panes at larger text sizes.
  [Resume remembered projects](apps/desktop/docs/recovery.md#resume-a-project),
  save all edited files, combine separate edits, close saved tabs and
  toggle line wrapping. The editor highlights common source tokens.
  Keep older background saves from replacing newer draft recovery copies.
  Search keyboard shortcuts, choose the next queued follow-up in each
  chat and open tracked changes after an agent writes a file. The voice
  trial explains local setup, pauses on clear speech and lets you choose
  shorter spoken replies or wait for playback before listening again.
  ([#216](https://github.com/umbral-au/axio/pull/216))
- [Review Desktop agent actions](apps/desktop/docs/chats.md#ask-about-a-project)
  one at a time. Inspect each proposed edit or command, approve it once
  or decline it. Run two read-only turns in separate chats. Use Activity
  to find waiting reviews and jump to unread replies. ([#214](https://github.com/umbral-au/axio/pull/214))
- Create files, inspect staged, unstaged and untracked changes, and jump
  from a patch to the matching line. Add a patch or file selection to a
  draft with one-step undo. The local voice trial can also send a draft
  to an agent after a separate opt-in and manual confirmation.
  ([#214](https://github.com/umbral-au/axio/pull/214))
- Navigate projects and files by keyboard, resize text between 85% and
  150% and optionally [recover tabs and pane sizes](apps/desktop/docs/recovery.md#opt-in-to-project-recovery).
  The live terminal exposes visible text to accessibility clients.
  ([#214](https://github.com/umbral-au/axio/pull/214))
- [Reopen long chats](apps/desktop/docs/chats.md#return-to-a-chat) beyond 4 MiB.
  Search saved questions, step through matches in earlier replies and
  recall recent prompts while browsing older pages. Optionally remember
  pinned chats, names and archive choices for seven days per project.
  ([#214](https://github.com/umbral-au/axio/pull/214))
- Page through `axio sessions` with `--offset`. Filter with `--search-stdin`
  or `--select-stdin`. Read redacted, role-tagged messages with
  `axio sessions export ID --json`. Use `--page latest` for one page
  and `--page all --snapshot TOKEN` to stream the same history.
  ([#214](https://github.com/umbral-au/axio/pull/214))
- Build [Axio Desktop](apps/desktop/README.md) on Linux and Windows as well as
  macOS. Open a file at a line and column, search across unsaved edits,
  switch tabs and review disk changes. Find text in replies, reviews and
  terminal scrollback. Recall prompts and follow running turns in Activity.
  ([#213](https://github.com/umbral-au/axio/pull/213))
- Opt in to [project recovery](apps/desktop/docs/recovery.md#opt-in-to-project-recovery)
  to reopen unsent prompts and unsaved edits after a restart. Restoring
  a copy leaves the file on disk untouched.
  ([#213](https://github.com/umbral-au/axio/pull/213))
- Try [local voice](apps/desktop/docs/voice.md#local-voice-in-the-regular-app) in a
  separate desktop build. Dictate an editable draft, ask about running
  turns or start a hands-free conversation with spoken replies. With
  echo cancellation available, speak to interrupt a reply. Microphone
  input is off by default.
  ([#213](https://github.com/umbral-au/axio/pull/213))
- See what each tool step in Axio Desktop acted on and why a turn failed. A project file a step names is a link that opens beside the chat, **Show details** reveals the engine's error output with credentials and home folder paths removed, and **Check setup in the terminal** types `axio doctor` for you to run. Errors stay until dismissed, Changes is marked out of date only after a save, a submitted terminal command or a finished turn, and turns start and stop normally even when the app was started with interrupts ignored. ([#212](https://github.com/umbral-au/axio/pull/212))
- Read formatted replies in Axio Desktop. Headings, lists, quotes, tables and code render as Markdown, any part of the conversation can be selected and copied, and a reply that is still arriving keeps your place. Links to project files open beside the chat, web links ask first, and Tab and Return walk and follow links from the keyboard. Screen readers also hear which chat and file are selected, which projects and changes are expanded and which panes are open. ([#211](https://github.com/umbral-au/axio/pull/211))
- Use Axio Desktop without a pointer. Tab and Shift-Tab reach every control with a visible focus ring, Control-Tab moves between the sidebar, chat, side pane and terminal, and text and focus colours meet contrast minimums. ⌘N now starts a chat, ⌘L focuses the prompt, ⇧⌘E focuses the open file and ⌘W closes the open pane before the window. ([#210](https://github.com/umbral-au/axio/pull/210))
- Reopen saved chats in Axio Desktop, keep separate drafts and review tracked changes beside a conversation. Undo and redo apply only to the focused editor. ([#206](https://github.com/umbral-au/axio/pull/206))
- Build [Axio Desktop for macOS](apps/desktop/README.md) from source to ask about saved project files, review manual edits and use a project terminal in one window. ([#204](https://github.com/umbral-au/axio/pull/204))
- Save terminal preferences for one folder with `/settings workspace` and restore global defaults with `/settings reset-workspace`. ([#202](https://github.com/umbral-au/axio/pull/202))
- Choose reduced motion to hide live timers and retry countdowns while keeping wait reasons and stop keys visible. ([#200](https://github.com/umbral-au/axio/pull/200))
- Follow light and dark terminal changes and drop hard-to-read accents without losing the draft. ([#198](https://github.com/umbral-au/axio/pull/198))
- Switch between compact, comfortable and detailed layouts while keeping theme and status preferences. ([#196](https://github.com/umbral-au/axio/pull/196))
- Choose footer fields with `/status fields` and see the approval policy during reviews. ([#194](https://github.com/umbral-au/axio/pull/194))
- Preview custom colour pairs and import named themes from the user’s `themes.json`. ([#192](https://github.com/umbral-au/axio/pull/192))
- Preview and save terminal preferences with `/settings`, including reasoning display and notifications. ([#190](https://github.com/umbral-au/axio/pull/190))
- Ring the terminal bell for approvals and long turns unless focused. ([#188](https://github.com/umbral-au/axio/pull/188))
- Show remaining context and partial session costs in `/usage`. ([#185](https://github.com/umbral-au/axio/pull/185))
- Filter `/resume` by session ID or first prompt while the list loads. ([#183](https://github.com/umbral-au/axio/pull/183))
- Inspect background commands with `/jobs` and stop one while a turn continues. ([#181](https://github.com/umbral-au/axio/pull/181))
- See why a tool needs approval and press `r` to decline with a reason while keeping your draft. ([#179](https://github.com/umbral-au/axio/pull/179))
- Follow the current task above the draft and use `/tasks` to see the full plan after resuming or branching. ([#177](https://github.com/umbral-au/axio/pull/177))
- Press Enter while a tool runs to steer the next step, or Alt+Enter to keep a separate follow-up. ([#175](https://github.com/umbral-au/axio/pull/175))
- Run queued follow-ups as separate turns and use `/queue edit N` or `/queue drop N` to manage individual prompts. ([#173](https://github.com/umbral-au/axio/pull/173))
- Click visible web addresses and workspace file locations in terminal replies. ([#171](https://github.com/umbral-au/axio/pull/171))
- Search recorded prompts, replies and folded tool results with `/` in the F3 inspector. ([#169](https://github.com/umbral-au/axio/pull/169))
- Toggle recent activity and available Responses summaries above the draft with Ctrl+T. ([#167](https://github.com/umbral-au/axio/pull/167))
- Read crowded Markdown tables with compact columns or stacked labels. ([#165](https://github.com/umbral-au/axio/pull/165))
- Preview and choose a fenced block with `/copy code`. ([#163](https://github.com/umbral-au/axio/pull/163))
- Navigate applied patches by file and hunk in F3 review. ([#161](https://github.com/umbral-au/axio/pull/161))
- Toggle spaces, tabs and line endings with `w` in the full proposed diff. ([#159](https://github.com/umbral-au/axio/pull/159))
- See which words changed in paired lines when reviewing a proposed diff with `d`, including with colour disabled. ([#157](https://github.com/umbral-au/axio/pull/157))

- Set multiple shortcuts in the user’s `keybindings.conf`. Conflicts report the line and keep the defaults. ([#153](https://github.com/umbral-au/axio/pull/153))

- Press Ctrl+X then Ctrl+E while idle to edit the draft in `VISUAL` or `EDITOR` and return to Axio for review. ([#151](https://github.com/umbral-au/axio/pull/151))

- Ctrl+R shows the matching line of multiline prompts. Down past the newest prompt restores your original draft after recall. ([#149](https://github.com/umbral-au/axio/pull/149))

- Page through command and file suggestions with Page Up and Page Down. Repeating Tab on a completed choice keeps undo intact. ([#147](https://github.com/umbral-au/axio/pull/147))

- Find matching text in the workspace with automatic scrolling and highlights across wrapped rows. ([#145](https://github.com/umbral-au/axio/pull/145))

- Jump between submitted prompts with your terminal’s OSC 133 navigation shortcuts. ([#142](https://github.com/umbral-au/axio/pull/142))

- Scroll the workspace, inspector and full diff with the mouse wheel. ([#140](https://github.com/umbral-au/axio/pull/140))

- Press `d` before approving an edit to read the complete proposed diff, including changes beyond the preview. ([#138](https://github.com/umbral-au/axio/pull/138))

- Follow running calls and press Enter to expand or collapse completed results in the inspector. ([#137](https://github.com/umbral-au/axio/pull/137))

- Search recent prompts and replies with `/` in the full-screen workspace, including after resume. ([#136](https://github.com/umbral-au/axio/pull/136))

- Complete design options with Tab, jump across drafts with Ctrl+Home and Ctrl+End, and edit folded pastes with F6. ([#135](https://github.com/umbral-au/axio/pull/135))

- Follow live replies and inspect activity with F3 or `/inspect` during a turn. ([#130](https://github.com/umbral-au/axio/pull/130))

- Opt into a one-second activity pulse in `/appearance`. Idle inspection skips unchanged frames. ([#124](https://github.com/umbral-au/axio/pull/124))
- Open full-screen session, activity and patch views with F3 or `/inspect`. ([#123](https://github.com/umbral-au/axio/pull/123))
- Preview and save terminal designs with `/appearance`. Choose a layout, theme and shortcut. ([#122](https://github.com/umbral-au/axio/pull/122))
- Search commands by description with `/palette`. Enter inserts a choice for review. ([#121](https://github.com/umbral-au/axio/pull/121))
- Fold successful reads and searches with `/activity grouped`. Ctrl+O opens individual calls. ([#120](https://github.com/umbral-au/axio/pull/120))
- Read highlighted code and use `/copy` or `/copy N` in terminals that allow OSC 52. ([#119](https://github.com/umbral-au/axio/pull/119))
- Choose a prompt frame with `/composer bare`, `rules`, `box` or `band`. ([#117](https://github.com/umbral-au/axio/pull/117))
- [Sign in with ChatGPT](README.md#sign-in-with-chatgpt) and choose a
  `chatgpt:` model to use your plan. Manage accounts with `axio auth`.
  Axio recognises streamed replies with generic headers and reports
  the HTTP status and format if it cannot read a stream. Progress updates,
  annotations and extra metadata can arrive after the answer text. Axio
  checks each item and waits for confirmation even when the final event
  omits a second copy of the reply. Axio rejects tool calls that name
  a different tool group or change groups mid-reply. If validation
  fails, the error names the check.
- On macOS, the first ChatGPT sign-in uses private files by default.
  Programs running as you can read both files. Choose Keychain with
  `axio auth storage chatgpt keychain`. Existing accounts keep their
  storage setting until you change it. API key storage is unchanged.
- Save or remove user defaults for the model, reasoning level and step
  limit with `axio config set --user` and `axio config unset --user`.
- Check queued prompts with `/queue`, bring them back with `/queue edit`
  or stop the turn and recover them with `/stop`.

#### Fixed

- [A stray key gives an agent nothing](apps/desktop/docs/chats.md#choose-what-the-agent-may-do)
  in Desktop. The questions before a first send, about what a chat may do,
  before a longer command runs and about agents at work when you quit now
  open with the keyboard on **Cancel**. In the Mac's own dialog, Space
  chose the last button, which could be **Work without asking**.
  ([#245](https://github.com/umbral-au/axio/pull/245))
- **Go on without asking** in Desktop counts from the agent's next
  question on. A question that already waits stays with you and comes to
  the front. Before, that click approved it too, even if you had not read
  it. ([#245](https://github.com/umbral-au/axio/pull/245))
- [Letting an agent keep working](apps/desktop/docs/agent-turns.md#keep-agents-working-after-you-quit)
  as you quit no longer lets it answer a question that Axio had not read
  yet. Axio first reads what each agent has written so far. If that takes
  longer than about a second, it stays open and says so. An agent whose
  record can't be read gets no permission to go on alone.
  ([#245](https://github.com/umbral-au/axio/pull/245))
- A long turn goes on after Axio compacts the conversation in the middle
  of it. The next requests no longer carry what the model thought before
  the compaction or while it wrote the summary. The newest Claude models
  refuse a request that does.
  ([#242](https://github.com/umbral-au/axio/pull/242))
- When Desktop asks you to sign in or save a key, it shows the full
  command, with the `axio` inside the app. Before, that command did not
  work without a separate install, or saved the key where the app does not
  look. ([#242](https://github.com/umbral-au/axio/pull/242))
- [Shortcuts keep working after a click](apps/desktop/docs/terminal.md#terminal-and-shortcuts)
  in Desktop. After Refresh, Stage file, Stop, **Combine separate edits**,
  hiding the sidebar or closing a dialog such as **History…**, they did
  nothing until you clicked into a text field, and an edited file stayed
  unsaved with no message. ⌘S or Ctrl+S now also saves an edited file while
  Changes, Files or the chat covers it, and names the file it saved.
  ([#241](https://github.com/umbral-au/axio/pull/241))
- The [install steps](README.md#install-the-alpha) for `0.1.0-alpha.1`
  now work when you paste them into a Mac's terminal, and Linux has steps
  of its own. A download that fails or does not match its checksum is no
  longer installed, on Windows either.
  ([#239](https://github.com/umbral-au/axio/pull/239))
- `axio ask` now runs as a [background job of a script](README.md#run-one-task)
  (`axio ask … &`) instead of stopping with "Could not register the
  interrupt handler". Ctrl+C leaves it running, as it does other
  background jobs.
  ([#236](https://github.com/umbral-au/axio/pull/236))
- A project's own [ask and deny rules](docs/architecture/engine.md#settings-and-trust)
  now apply before you trust its folder, so a new clone or worktree is no
  longer less strict than the original. They can only make Axio ask or
  refuse more, and a refusal names the file. A project's model and
  reasoning level still wait for your trust, and choosing **No** turns
  its rules off too.
  ([#234](https://github.com/umbral-au/axio/pull/234))
- Block undo when a command changed the same file, another edit came
  between two file writes, or the containing folder now points elsewhere.
  ([#226](https://github.com/umbral-au/axio/pull/226))
- [Combine several independent file edits](apps/desktop/docs/editor.md#save-all-files-and-resolve-conflicts)
  without losing your selection. Undo restores the previous selection
  instead of selecting the whole file on macOS. Desktop recognizes
  matching external saves and refuses ambiguous edits to repeated lines.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- Keep [your place in a reply](apps/desktop/docs/chats.md#read-a-reply) and the
  words you selected when switching chats or projects. Keep Find focused
  when a saved chat finishes loading. Respect a scroll or Find jump even
  when a reply changes before the next repaint.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- Resume saved chats in background projects without replacing a draft.
  Show which saved chats have recovered follow-ups waiting. Reopen
  closed files in their previous positions and skip missing files.
  Keep your place when another tool inserts lines and retrace jumps
  to unchanged lines after editing.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- Keep the selected Desktop file when adding a line number in Quick
  Open. Wait for results on an early Return and ignore outdated clicks.
  Search by words in a path and use Page Up and Page Down in long lists.
  Keep the selected match when opening Replace and remember the
  replacement for the same search across files in a project.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- Keep Desktop terminal selections attached to their text as output
  scrolls. Leave the clipboard alone if selected text is lost. Keep
  controls in reach in short windows and let Linux users read and answer
  confirmations with the keyboard. Preserve the reading position when
  switching files and stop word deletion at line breaks on Windows and
  Linux. Restore the file conflict when undoing a combined edit. Keep
  files open if they disappear while you decide whether to close.
  ([#219](https://github.com/umbral-au/axio/pull/219))
- Keep Stop and Decline available during Desktop model checks. Warn about
  actions with missing results and protect open copies of deleted files.
  Keep the words captured at the dictation limit and explain interruptions.
  Accept CRLF in bracketed terminal paste. Preserve a failed first
  question alongside a new draft. Keep Find open on save and let Undo
  reverse Replace all immediately. Check unsaved work on macOS system Quit.
  ([#218](https://github.com/umbral-au/axio/pull/218))
- Keep the last eligible edits on Desktop quit, explain skipped recovery
  items and handle nested Windows paths. Handle incomplete UTF-16 in the
  Mac editor without modifying the document or its undo history.
  ([#217](https://github.com/umbral-au/axio/pull/217))
- Keep retried replies from repeating text. Show a provider failure even
  after declining an action and describe the active review permissions
  when resuming a session.
  ([#217](https://github.com/umbral-au/axio/pull/217))
- Preserve composed text and modified keys in terminal programs, reject
  stale input after refocusing and bound the wait for a shell to exit on Unix.
  Keep keyboard focus in the visible pane when hiding the terminal in a
  narrow window.
  ([#217](https://github.com/umbral-au/axio/pull/217))
- Reduce local speech delays after a pause and discard an early
  transcription if the speaker continues.
  ([#217](https://github.com/umbral-au/axio/pull/217))
- Exclude session IDs that need redaction from lists and paged exports.
  They no longer displace chats you can reopen.
  ([#214](https://github.com/umbral-au/axio/pull/214))
- Keep unchanged lines between separate edits in Desktop draft review.
  Change markers now sit in the margin, so they stay out of Find and Copy.
  ([#214](https://github.com/umbral-au/axio/pull/214))
- Keep headings inside saved replies from appearing as questions in
  Desktop. Opening a question from search skips earlier replies quoting it.
  ([#214](https://github.com/umbral-au/axio/pull/214))
- Keep undo and redo for each file and chat draft in Axio Desktop after reviewing edits, saving or switching files, chats and projects. ([#209](https://github.com/umbral-au/axio/pull/209))

- Keep the header and composer visible in Axio Desktop when the terminal is open, and stop edit review from tinting the whole file. ([#208](https://github.com/umbral-au/axio/pull/208))

- Keep queued prompts in the draft when stopping a turn just as it finishes. ([#155](https://github.com/umbral-au/axio/pull/155))

- Combine small updates to a streaming line into fewer redraws while keeping input responsive. ([#128](https://github.com/umbral-au/axio/pull/128))

- Keep menu choices visible in short windows and clarify what Enter does in narrow file pickers. ([#126](https://github.com/umbral-au/axio/pull/126))

- Point to `/provider` in the footer and `/status` when setup is incomplete. ([#125](https://github.com/umbral-au/axio/pull/125))

- On macOS, Axio reuses one successful ChatGPT Keychain unlock while
  it runs. Browsing models no longer requests stored API key values.
- Opening `@` refreshes files changed outside Axio, including renames.
- A retry notice identifies the incomplete reply even when no text from
  it reached scrollback.
- Polling a background command as it exits no longer loses its last
  output.

## 0.1.0-alpha.1 (16 December 2026)

This is the first candidate in a new version series. It does not
replace existing installations. Names marked as working names, such as
`AXIO_DIR`, may change before the first public release.

### Breaking

- Axio refuses an unknown provider in `NAME:ID`. For an OpenAI id
  containing a colon, use `openai:ft:…` in place of `ft:…`
  ([#81](https://github.com/axio-sh/axio/pull/81)).
- `axio ask --session ID` exits 2 for a session from another folder.
  Run it in the original folder or confirm the change interactively
  with `axio --session ID` ([#81](https://github.com/axio-sh/axio/pull/81)).

- This is a new codebase. It never reads, writes or migrates the data
  of earlier Axio releases in `~/.axio` or `AXIO_HOME`
  ([decision 8](docs/decisions.md#8--data-location-and-earlier-data)).
- `AXIO_OPENAI_ENDPOINT` and `AXIO_ANTHROPIC_ENDPOINT` are now the
  development-only `AXIO_DEV_OPENAI_ENDPOINT` and
  `AXIO_DEV_ANTHROPIC_ENDPOINT`. With either set, the key comes only
  from `AXIO_DEV_KEY`, never from `OPENAI_API_KEY` or
  `ANTHROPIC_API_KEY`, so a cloud key goes only to its official
  endpoint. Define a compatible server as an endpoint in
  `user-settings.json` instead
  ([decision 19](docs/decisions.md#19--local-model-servers), [#46](https://github.com/axio-sh/axio/pull/46)).

### Added

- Maintainers can give Axio bugs from its own history with
  `just live --task past-fixes`, on `opencode-go:deepseek-v4.1-flash`.
  Each of four past fixes runs in a project exported at the fix's
  parent, with no Git history and only the fix's tests added. The check
  passes a fix only when its regression tests pass in the check's own
  run, the tests are unchanged and only Rust source has changed. Each
  fix has its own token allowance, and the check reads the
  subscription's usage before each one. `--verify-tasks` checks the
  table without a model or key
  ([#102](https://github.com/umbral-au/axio/pull/102)). A fix that does
  not pass keeps Axio's events beside the record, keys redacted, so its
  run can be read afterwards
  ([#103](https://github.com/umbral-au/axio/pull/103)).
  `--provider anthropic` runs the same fixes on Anthropic,
  `claude-haiku-5-5` by default, charged to the US$10 monthly cap. Each
  fix stops at US$1.00 unless `--allowance` sets another, its requests
  are compacted below 128,000 tokens, and the check refuses to start
  when the fixes' worst cases, US$5.30 for all four by default, pass
  what the month has left
  ([#107](https://github.com/umbral-au/axio/pull/107)).
  `--provider openai` runs them on OpenAI the same way, `gpt-5.4-nano`
  by default ([#108](https://github.com/umbral-au/axio/pull/108)).

- The manual **Alpha release** workflow builds and tests the archives
  on all three platforms exactly as the rehearsal does, checks each
  archive's SHA-256 against its build record, writes `SHA256SUMS` and
  creates a draft GitHub prerelease of that commit, with notes from this
  changelog. The archives are unsigned. The owner reviews and publishes
  the draft by hand. [Install the alpha](README.md#install-the-alpha)
  as `axio-alpha`, beside any earlier `axio` and `ax`
  ([#101](https://github.com/umbral-au/axio/pull/101)).

- Maintainers can run the Stage 07 task against OpenCode Go with
  `just live --task first-usable`, which uses
  `opencode-go:deepseek-v4.1-flash`. Axio fixes a planted bug in an
  invented project, is stopped while its tests run and continues the
  session, and the check judges the result itself. These runs are
  bounded in tokens and by the subscription's usage, which the check
  reads before and after, and are never charged to the spending cap.
  OpenCode Go requests now ask for at most 32,768 output tokens, as the
  other built-in providers' requests do, which the token bound relies
  on. Endpoints you define still leave the limit to their server.
  `AXIO_DEV_OPENCODE_GO_ENDPOINT` names a compatible endpoint for
  development. The spending record moves to format 2, which older
  checkouts refuse ([#98](https://github.com/umbral-au/axio/pull/98)).

- Use `axio ask --strict` or `axio -p --strict` to exit 1 if a tool
  failed, was refused or did not finish, or command cleanup was
  incomplete. Completed edits stay in place. The JSON result includes
  `turn_outcome`, `strict` and `cleanup`
  ([#88](https://github.com/axio-sh/axio/pull/88)).

- Browse this branch's changes with `/undo list`, or use `/undo 1`
  to preview the latest set. The review lists files to restore or
  remove. Press `r` to confirm or Esc to cancel. An earlier set can
  be undone while newer, unrelated changes stay in place
  ([#87](https://github.com/axio-sh/axio/pull/87)).

- Open provider setup with Ctrl+G while keeping a draft. Recall prompts
  with ↑ and ↓ or search this branch with Ctrl+R. Inspect settings and
  their sources with `axio config`, `axio config get NAME` or `/config`
  ([#83](https://github.com/axio-sh/axio/pull/83)).

- Use `/status` to check the workspace, model and resume command,
  `/usage` to inspect turn and session totals and `/exit` to leave
  an idle session ([#82](https://github.com/axio-sh/axio/pull/82)).

- Browse providers and models side by side with `/provider` and `/model`.
  Add a missing built-in key without leaving the session. In the shell,
  try `axio providers`, `axio models --ready --provider NAME` and
  `axio help auth set` ([#80](https://github.com/axio-sh/axio/pull/80)).
- Command cleanup now waits for the process group to end after a kill,
  including tracked descendants on Windows
  ([#80](https://github.com/axio-sh/axio/pull/80)).
- See the active model, context and estimated spend beside the prompt.
  Waits show elapsed time. Reviews and pickers take focus, and blank
  lines separate prompts, activity and answers. The model list puts the
  current choice first, followed by ready models. Get examples with
  `axio COMMAND --help` ([#78](https://github.com/axio-sh/axio/pull/78)).

- Save, list and remove provider keys with `axio auth`. OpenCode Go
  joins OpenAI and Anthropic as a built-in provider. Environment keys
  take precedence over saved keys
  ([#77](https://github.com/axio-sh/axio/pull/77)).

- `axio models` lists the models `/model` offers, with their context
  windows, prices and reasoning levels where known and the variable a
  model's key still needs. Words after it narrow the list, and `--json`
  writes one object per model. `axio doctor` checks the folders,
  settings files, project trust, default model, its key and the
  endpoints, with a fix for each problem and `--json` output, and exits
  1 when a check fails. Neither makes a request or prints a key
  ([#77](https://github.com/axio-sh/axio/pull/77)).
- `axio sessions` lists the current folder's sessions, newest first,
  with `--search`, `--limit` and `--json`. `axio sessions export`
  writes a session as Markdown, chosen by id or `--latest`, to stdout
  or a new file with `--output`; `--full` adds tool inputs and outputs,
  and credentials are redacted. Neither opens a connection
  ([#77](https://github.com/axio-sh/axio/pull/77)).

- `axio -p` and `axio --print` run one task with the options of
  `axio ask`. Without a prompt argument, they read the whole pipe
  as one prompt, including line breaks
  ([#75](https://github.com/axio-sh/axio/pull/75)).

- `/undo` reverts the latest turn's `edit_file` and `write_file` changes
  using byte-exact prior data stored privately beside `sessions/`,
  preserving line endings, byte-order marks and file permissions, and
  removing files created in that turn. Every file is hash-checked before
  an atomic restore; if any file changed outside Axio, nothing is
  restored until you choose `r` to restore only the unchanged files, `d`
  to inspect the difference, or `Esc` to cancel. Files changed by shell
  commands are detected separately, listed as untracked and never
  restored automatically. Resuming a session (`--continue`, `--session`
  or `/resume`) summarises files changed in the session, files edited or
  removed outside Axio and untracked command changes, and `axio ask
  --continue` reports externally changed files on stderr and emits a
  `resume.files` JSON event
  ([#76](https://github.com/axio-sh/axio/pull/76)).

- `@` in the interactive prompt opens a file picker over the files in
  the working directory. It skips what `.gitignore` ignores and what a
  `read_file` deny rule covers, and it starts no process. ↑ and ↓
  choose, Tab completes and Enter inserts the path. Sending `@path` or
  `@path:10-40` reads that file or line range, so an edit of a file
  that changed since is refused as stale. A name that was not selected
  is not read
  ([#76](https://github.com/axio-sh/axio/pull/76)).
- `edit_file` can apply several replacements to one file in a single
  approval and write. Set `replace_all` on a replacement to change every
  occurrence. The model receives counts and the first changed line,
  while the approval still shows the diff
  ([#72](https://github.com/axio-sh/axio/pull/72)).

- `axio` with no arguments opens an interactive session: an inline
  transcript, a multi-line prompt editor, approvals that show an edit's
  diff, Esc to stop a running command, Ctrl+C to stop the turn, and
  Ctrl+D on an empty prompt to exit
  ([#25](https://github.com/axio-sh/axio/pull/25),
  [#28](https://github.com/axio-sh/axio/pull/28),
  [#31](https://github.com/axio-sh/axio/pull/31)).
- `axio ask` runs one task without a terminal, from an argument or the
  first line of stdin. `--allow`, `--ask` and `--deny` set approval
  rules, `--json` writes JSON Lines events, and the exit status says how
  the task ended ([#27](https://github.com/axio-sh/axio/pull/27)).
- Tools that read files, make exact edits that refuse stale reads, write
  files, and run shell commands whose timeouts stop the whole process
  tree ([#19](https://github.com/axio-sh/axio/pull/19),
  [#22](https://github.com/axio-sh/axio/pull/22),
  [#24](https://github.com/axio-sh/axio/pull/24)).
- `find_files` finds files by glob without running a command. It skips
  what `.gitignore` files and `.git/info/exclude` ignore, keeps hidden
  files, stays inside the working directory, lists at most 500 paths and
  says how many matched. It runs without approval, as a read does, and
  `find_files:PATTERN` rules match the folder it searches. It never
  names or counts a path that a `read_file` or `find_files` deny rule
  matches, and skips a folder such a rule covers whole
  ([#63](https://github.com/axio-sh/axio/pull/63)).
- `search_files` searches file contents for literal text or a regular
  expression without running a command, using the same walker as
  `find_files` or searching one named file. It can list matching lines with
  context, only file names or counts, pages with `limit` and `offset`,
  and cuts long lines around the match. Binary files are skipped and
  counted. It runs without approval, as a read does. A `read_file` or
  `search_files` deny rule excludes files from matches and match totals.
  Axio reports how many files and folders it withheld. A `read_file`
  ask rule keeps the matching files unread. Regular
  expressions use `regex-lite`, which adds about 50 KB
  ([#65](https://github.com/axio-sh/axio/pull/65)).
- A shell result whose output is too long to return whole still shows
  its start and end, and now names a handle such as `out-1` for the
  whole output, which the session saves. `read_output` reads it back
  by line range or lists the lines that match a pattern, in the same
  run, after `--continue` or `--session` and on every branch. It runs
  without approval, and `read_output` rules can ask for or deny it.
  Saved output is private to you, beside the session's log, and is
  capped at 128 MiB per command and 1 GiB per session; a cancelled
  command keeps what it printed
  ([#73](https://github.com/axio-sh/axio/pull/73)).
- `shell` can start a command in the background, such as a server or a
  watcher, and returns a handle such as `bg-1` at once. The new
  `process` tool polls it for the output since the last poll, waiting
  up to 60 seconds for more if asked, writes to its input and stops it
  with everything it started. A command that ends between calls is
  announced after the next result. Starting one follows the same rules
  as any command; polling and stopping run without approval, writing
  input needs approval by default, and `process` rules, which take no
  pattern, can allow, ask for or deny them. At most 16 are open at once,
  and every background command stops when the session ends or Axio
  exits. A continued session numbers its handles after those of its
  earlier runs and branches, so an old handle never names a new command
  ([#76](https://github.com/axio-sh/axio/pull/76)).
- OpenAI Responses models through `--model ID` or `AXIO_MODEL`, with the
  key from `OPENAI_API_KEY`
  ([#26](https://github.com/axio-sh/axio/pull/26),
  [#30](https://github.com/axio-sh/axio/pull/30)).
- Anthropic models through `--model anthropic:ID`, with the key from
  `ANTHROPIC_API_KEY` ([#34](https://github.com/axio-sh/axio/pull/34)).
- Every session is recorded as a checksummed, append-only log in Axio's
  data directory ([#20](https://github.com/axio-sh/axio/pull/20)).
- `--continue` resumes the latest session in the folder, `--session`
  opens one by id or path, `/branch` starts again before an earlier
  prompt, and the interactive session prints its resume command on
  exit. A command cut off before its result is reported as possibly
  partly run and never run again
  ([#35](https://github.com/axio-sh/axio/pull/35)).
- `/resume` in the interactive session lists this folder's other
  sessions, newest first, with when each was last active, its first
  prompt and its size in turns, and continues the one you choose.
  Sessions open in another Axio or written by a newer version are
  marked and cannot be chosen
  ([#44](https://github.com/axio-sh/axio/pull/44)).
- `AGENTS.md` files from the repository and a personal instruction file
  go with every request, within size and link limits
  ([#36](https://github.com/axio-sh/axio/pull/36)).
- `/compact` replaces older turns with a structured summary, while the
  session log keeps everything
  ([#36](https://github.com/axio-sh/axio/pull/36)).
- Each request tells the model where it is working: the folder,
  operating system, shell, date, model, what runs without approval, and
  the Git branch or commit, read from `HEAD` without running Git. In a
  project whose settings you trust, Git also summarises the working
  tree, with its configured hooks and filters switched off, as the trust
  question now says. The section is recorded when the session starts
  and sent unchanged after resume
  ([#66](https://github.com/axio-sh/axio/pull/66)).
- Settings files set the model, approval rules and instruction size
  limits: `user-settings.json` beside the personal instruction file,
  then a project's `.axio/project-settings.json` and
  `.axio/local-settings.json`, with `AXIO_MODEL` and flags above them.
  A mistake is reported with its file, line and the closest setting
  ([#39](https://github.com/axio-sh/axio/pull/39)).
- A project's settings apply only after you trust its folder, which
  `axio` asks about once. They can choose the model and add ask and deny
  rules, but never allow rules or instruction limits. `axio ask` never asks, and reports the settings it left
  off ([#39](https://github.com/axio-sh/axio/pull/39)).
- Model endpoints in `user-settings.json` that speak the Chat
  Completions API, chosen with `--model NAME:ID` for a model the
  endpoint lists. A hosted endpoint needs HTTPS. A model server on your
  machine, marked `"local": true`, may use plain HTTP, is reached only
  on loopback addresses, needs no key, and never receives
  `OPENAI_API_KEY`, `ANTHROPIC_API_KEY` or another endpoint's key. A
  project's settings can choose among these models but never define an
  endpoint ([#46](https://github.com/axio-sh/axio/pull/46)).
- Token usage and an estimated cost for each turn: a line after the
  turn in the interactive session and on `axio ask`'s stderr, and the
  interactive session's total on exit. JSON events gain `step.usage`
  for each reply and `cost`, `session_usage` and `session_cost` in the
  result, and `usage` gains `cache_write_tokens`. Estimates use a
  catalogue of OpenAI and Anthropic models bundled with Axio, with each
  model's context window, limits and prices and the official page and
  date each was checked. A cost Axio cannot estimate, such as for an endpoint's
  model, is unknown rather than zero. Session logs record each reply's
  usage, so totals survive resume and compaction
  ([#49](https://github.com/axio-sh/axio/pull/49)).
- Sessions compact on their own. Before a request whose context use is
  over the model's threshold, nine tenths of the room a known model
  leaves for input, Axio summarises older work first, including the
  turn's own, and says so: as a row in the interactive session, on
  `axio ask`'s stderr, or as `compaction.started` and
  `compaction.completed` JSON events. A tool call always stays with its
  result. `compaction.thresholds` in `user-settings.json` changes a
  model's threshold, or gives one to an endpoint's model
  ([#54](https://github.com/axio-sh/axio/pull/54)).
- `just build` makes a release build stamped with its commit, which
  `axio --version` then shows. The README explains how to keep such an
  evaluation build apart from development checkouts, with its own
  `AXIO_DIR`, to use Axio on real work
  ([#57](https://github.com/axio-sh/axio/pull/57)).
- `s` on a command's approval approves it for the rest of the
  interactive session: each command of the line that no rule decides,
  exactly as written, listed before you choose. Session rules stay in
  memory, never beat a deny or ask rule, and a new or resumed session
  starts with none. Edits are still approved one at a time. `/permissions`
  lists every rule that applies and where it comes from, and the
  project rules left off and why, without sending anything to the
  model ([#61](https://github.com/axio-sh/axio/pull/61)).
- A command line that starts with `cd` into a folder inside the
  workspace, then `&&`, needs no rule for the `cd`, in `axio ask` too;
  the commands after it are judged as usual
  ([#61](https://github.com/axio-sh/axio/pull/61)).
- Reasoning levels from off to max, chosen with `axio ask --reasoning
  LEVEL`, the `reasoning` setting, which a trusted project may set, or
  `/reasoning LEVEL` in a session, where `/reasoning` shows the
  model's levels and the one in effect. OpenAI models get
  `reasoning.effort`, Anthropic models adaptive thinking with an effort
  or a thinking budget, and endpoints that list their levels
  `reasoning_effort`. A level the model lacks becomes the nearest it
  has, with a notice, and none is sent where the bundled catalogue or
  the endpoint does not list the model's levels. xhigh and max raise
  the output limit, and automatic compaction starts earlier to leave
  room for it, while a summary request reasons at high at most. The
  JSON result gains `reasoning`, and session logs record each change
  ([#64](https://github.com/axio-sh/axio/pull/64)).
- A rate limit, an overload, a server or gateway error (500, 502 or 504)
  or a dropped connection before any of the reply arrives no longer ends
  the turn. Axio waits and sends the
  request again, up to four attempts, honouring the provider's
  `Retry-After` up to 60 seconds. Each wait counts down in the
  interactive session, is written to `axio ask`'s stderr and, with
  `--json`, is a `step.retrying` event. Esc or Ctrl+C stops it at once.
  A compaction's summary request is sent again the same way, and its
  waits show as the compaction's.
  When the attempts run out, the error says how many were made. Quota,
  key and rejected-request errors, including a server error that blames
  the request, still end the turn at once
  ([#67](https://github.com/axio-sh/axio/pull/67)).
- Type `/` at the start of a draft to filter local commands. Use ↑
  and ↓ to choose, Tab to complete, Enter to run and Esc to hide the
  menu. `/help` lists the commands. Unknown commands stay in the
  editor with a suggested correction. Paths such as `/usr/bin/env`
  still start ordinary prompts. `/new` starts fresh and leaves the
  previous session available through `/resume`.
  `/model` lists models from the catalogue and configured endpoints,
  with prices, windows and reasoning levels where known. Enter
  switches models for the session and keeps the conversation.
  Ctrl+S also saves the default in `user-settings.json`, preserving
  other settings but rewriting the formatting. Use `/model ID` to
  switch directly or `axio --model ID` to choose at launch
  ([#70](https://github.com/axio-sh/axio/pull/70)).
- If the provider rejects a request as too long before returning
  output, Axio tries to compact older work and resend the request
  once per turn. It keeps completed tool results. If there is no
  older work to summarise or the retry still overflows, the turn
  stops. Compaction events now name the trigger, and
  `step.retrying` reports `context_length`
  ([#71](https://github.com/axio-sh/axio/pull/71)).
- The usage line shows how much context the latest reply used, such
  as `context 529 of 2,000 tokens (26%)`. It marks estimates and
  unknown windows. `axio ask --json` includes `context` in turn
  `step.usage` events and the result. Set `context_windows` for
  models at a configured endpoint to show their sizes in `/model`
  and enable automatic compaction. Explicit `compaction.thresholds`
  still take precedence ([#71](https://github.com/axio-sh/axio/pull/71)).
- A running command shows its latest five lines below its row and how
  long it has run, such as `Running cargo test · 12 s`, and folds the
  lines away when it succeeds. Searches count their seconds too.
  Ctrl+O lists the session's finished call rows, newest first, and
  Enter shows the chosen row's details: the command or file, any diff
  it applied and the result the model received. Without `--json`,
  `axio ask` reports each call on stderr in the same words, such as
  `Read notes.txt` or `Ran cargo test · done in 4.2 s`, with the end
  of a failed command's output below it. JSON events are unchanged
  ([#74](https://github.com/axio-sh/axio/pull/74)).
- The interactive session renders answers as Markdown as they stream:
  headings, emphasis, inline code, lists and task lists, quotes, rules,
  fenced code and tables. Prose wraps between words, list and quote
  marks stay beside every row, tables fit the window, and a link shows
  its target after its label. Code lines stay whole in scrollback, so
  they copy intact. Session logs, `axio ask` and JSON keep the model's
  text as written. An applied diff over 20 lines shows its first hunk,
  at most 20 rows, and says that Ctrl+O shows the whole diff
  ([#76](https://github.com/axio-sh/axio/pull/76)).

### Changed

- A turn may send up to 200 requests instead of 50, so a broad change
  across many files no longer stops partway. `turn.max_steps` in
  `user-settings.json` changes the limit for `axio ask` and the
  interactive session, and `axio ask --max-steps N` changes it for one
  run, each from 1 to 1,000. The stop message names the limit that
  applied, and the `--json` result reports it as `max_steps`
  ([#109](https://github.com/umbral-au/axio/pull/109)).

- A long turn carries on after automatic compaction instead of starting
  over. On a large window it keeps up to a quarter of the threshold
  verbatim, so one step of large reads is no longer all summarised. The
  summary request carries the model's newest reasoning whole, including
  reasoning the model may not see again, and asks for the
  files read with the code facts found, the planned edits and the next
  step ([#105](https://github.com/umbral-au/axio/pull/105)).

- `just live --task past-fixes` now gives each fix the command tests
  its pull request changed, so no test in the project still expects
  the behaviour the report calls a bug. Axio may also create files
  with `write_file`, so a fix can add a Rust source file, as two of the
  original fixes did. Only Rust source outside the tests may still
  change ([#104](https://github.com/umbral-au/axio/pull/104)).

- Axio now lives at [umbral-au/axio](https://github.com/umbral-au/axio).
  Existing clones can update their remote with
  `git remote set-url origin https://github.com/umbral-au/axio.git`
  ([#96](https://github.com/umbral-au/axio/pull/96)).

- The optional terminal rehearsal breaks down the p95 launch into
  process creation, time to terminal setup and time to the first editable
  frame. It excludes test environment preparation
  ([#91](https://github.com/axio-sh/axio/pull/91)).

- The provider picker shows where a key comes from. It saves a default
  with Ctrl+S only when a model has focus. The picker, `axio providers`
  and `axio doctor` clarify that local checks cannot confirm account
  access ([#90](https://github.com/axio-sh/axio/pull/90)).

- Linux and Windows checks are required for code changes. macOS remains
  visible on pull requests and required in release rehearsal. Size,
  allocations and resume timing run nightly and on demand
  ([#89](https://github.com/axio-sh/axio/pull/89)).

- Choosing undo from a partial slash command opens the list. Typing
  `/undo` in full still restores the latest set when every file matches.
  Shell changes stay in the list after undoing file edits from the
  same turn, including after resume
  ([#87](https://github.com/axio-sh/axio/pull/87)).

- The private alpha rehearsal checks session recovery after renaming
  and reinstalling the executable. Each job records the executable
  and archive sizes and SHA-256 digests
  ([#85](https://github.com/axio-sh/axio/pull/85)).

- The file picker refreshes after edits, commands and undo. Idle terminal
  sessions skip unchanged layouts and check for resize once a second.
  Ctrl+R keeps the selected prompt when a turn finishes
  ([#84](https://github.com/axio-sh/axio/pull/84)).

- The model picker shows where typing goes and which pane has focus.
  Command and file menus keep the workspace visible when space allows.
  Starting at home or the filesystem root explains the scope of reads
  ([#82](https://github.com/axio-sh/axio/pull/82)).
- Replies wrap prose at up to 100 columns and keep code lines intact.
  Interactive turn summaries omit unknown prices and window sizes.
  `/usage` gives the full breakdown. Headless output is unchanged
  ([#82](https://github.com/axio-sh/axio/pull/82)).

### Removed

- The temporary `axio demo` command, which counted the bytes and words
  of one line of stdin offline. `axio ask` reads a prompt from stdin
  with the same limits and refusals ([#41](https://github.com/axio-sh/axio/pull/41)).

### Fixed

- A reply that breaks off part-way, because it ended early, the
  connection failed or stalled, or the stream reported an overload or
  server error, is discarded and its step sent again, at most twice,
  instead of ending the turn. The session, the next request and
  compaction never see the partial reply. The terminal marks its text
  as discarded, and `axio ask` with stdout redirected writes only the
  reply that completed. With `--json`, `step.retrying` has `broken`
  and the `discarded` item ids, and `ended_early` is a new reason. A
  silent body now waits 120 s rather than 30 s, since Anthropic models
  send nothing while they think
  ([#110](https://github.com/umbral-au/axio/pull/110)).

- OpenCode Go models keep their reasoning across the steps of a task.
  Requests that offer tools send each earlier reply's reasoning back as
  `reasoning_content`, as the DeepSeek and Kimi models require, including
  in a continued session. Without it, `deepseek-v4.1-flash` planned each
  step again from the start. Endpoints you define are never sent the
  field ([#106](https://github.com/umbral-au/axio/pull/106)).

- Setup, help and recovery commands use the launcher you started, such as
  `axio-alpha`, so you can keep two installations side by side. Switching
  models or resuming with a different model tells the new model about
  the change on the next prompt without editing your draft
  ([#86](https://github.com/axio-sh/axio/pull/86)).

- File completion keeps large pastes intact. Quote paths with spaces
  and Unicode as in `@"my notes/café.md":2-3`
  ([#81](https://github.com/axio-sh/axio/pull/81)).
- Esc during command preparation prevents launch. A failed branch
  leaves the current history intact, and activity details stay in
  their session. Resume hints keep recognised launcher names and
  shell-safe temporary model ids
  ([#81](https://github.com/axio-sh/axio/pull/81)).

- A trusted folder's decision now covers what its
  `.axio/project-settings.json` and `.axio/local-settings.json` would
  apply, whether or not Git tracks them. When either changes what it
  would apply, `axio` asks again and `axio ask` leaves both off until you
  do. A decision recorded before this change is asked about once more.
  No trust is used, with a notice saying why, from a trust record that
  cannot be read, or on Unix from a record or data folder that other
  users can change, or when `HOME` is unset. Sessions are refused from
  such a data folder too ([#43](https://github.com/axio-sh/axio/pull/43)).
- A continued session keeps what the model read and wrote, so it can
  edit a file that has not changed since without reading it again; a
  file changed since is still refused as stale. A branch keeps what the
  model had seen where it starts. Session logs record each such file's
  path and content hash, never its contents, and older logs continue as
  before ([#45](https://github.com/axio-sh/axio/pull/45)).
- Without a model, the interactive session named only `OPENAI_API_KEY`.
  It now says how to choose a model, names both providers' key
  variables and points to endpoints in user settings
  ([#44](https://github.com/axio-sh/axio/pull/44)).
- On Linux and macOS, commands Axio started no longer keep running after
  Axio is killed, crashes or exits without stopping them. A watcher
  ends them as Axio would: it asks them to stop, then kills any still
  running 3 seconds later. While a command runs, the watcher shows as a
  second `axio` process (`axio-watcher` on Linux). Windows already
  ended them ([#47](https://github.com/axio-sh/axio/pull/47)).
- `axio ask` wrote model text to a terminal unchanged, so a model could
  set the clipboard or the window title, or clear the screen, through
  escape sequences in its answer. Answer text bound for a terminal and
  every stderr line now lose control characters and escape sequences,
  and show bidirectional overrides as escapes, as the interactive
  session does. An answer redirected to a file or a pipe keeps the
  model's bytes. `--json` now also escapes C1 and bidirectional control
  characters, which changes no decoded value
  ([#60](https://github.com/axio-sh/axio/pull/60)).
