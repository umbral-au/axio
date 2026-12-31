# Chats

To connect an account or save a key, see [Settings and accounts](settings.md).

## Ask about a project

Open a folder and type in the composer, or write on the scratchpad and
choose **Move draft to project**. If the project already has a draft, the
scratchpad keeps yours. Opening a folder never sends a prompt.

**Default model** follows the CLI configuration. If that names none, Axio
opens the model menu when you send and keeps your draft. Open the menu
yourself to search the CLI's offline catalogue for this chat. Each row says
whether the model uses your ChatGPT plan or an API key. Those you can use
at once come first. For an unlisted model
enter a complete `openai:ID`, `anthropic:ID` or `opencode-go:ID`. Use
**Reasoning** to choose a supported level. Unknown models use their
default. Choosing a model sends nothing. The buttons under the
prompt show the choice for the next turn, and so does the confirmation.
In a narrow window or with larger text, they keep their usual width while
the words beside them give way: first how to make a new line, then the model
of the last turn, the key that sends and the words on **New worktree…**. Only
then do they get narrower. The button shortens a model name of more than 28
letters in the middle. The list has the whole name, and so does the line that
stands there while a turn runs, as far as it fits.

Axio remembers the last model and reasoning level you chose, also after you
quit. The next project you open starts with them. A new chat, or a saved one
that you open again, starts with those of the chat you were in. Choose
**Default model** or **Reset settings…** in Settings to go back.
Only the model's name and the level are kept, in Axio's data folder. If the
model needs a key or a sign-in that is gone, Axio says so when you send.

If a folder you open is not in Git, Axio tells you, because nothing there
can bring back what a command changes. Choose your project's own folder.

The helper uses the CLI's settings, credentials
and session storage. Run `axio doctor` in the terminal to check setup.
Axio finds the [tools you installed](settings.md#find-your-developer-tools) for
commands and Git hooks.
The conversation shows retries, token counts and estimated cost when the
engine reports them. Once the chat has cost more than its last turn, the
cost of the whole chat stands beside it. Estimates are not a billing
record. See also [what changed beside a turn](#what-changed-beside-a-turn).

Click **Send** or press **Return** (Enter on Windows and Linux). The first
time in a chat, review the project and model. Later prompts [send straight away](#choose-what-the-agent-may-do).
A click that brings Axio back from another app only shows the window. Click
once more to send. **New worktree…**, **Queue**, **Send next** and **Resume**
work the same way. The **Stop** button takes the first click. On Linux with
X11 the first click can count everywhere.
The provider may receive the prompt, previous conversation, instructions
and saved files, including hidden files that the editor omits. Usage may
incur charges. Only use folders you trust. Unsaved buffers and terminal
output are not attached automatically.

### How full is this chat?

**Context 34%** under the message box means the latest request used
about a third of the space the model can work with at once. At 80% the
label adds **High**. A screen reader gives both counts, for example
“68,400 of 200,000 tokens”.

The label makes way for the controls in a narrow chat. From 80% on, the
number alone stays there, such as **82%**. The label keeps the last
number until the next turn reports its own. A new chat or a different
model starts without one, and so does a chat you reopen. With **Default
model**, Axio looks up which model that is when you send or open the
list of models, and shows no number before that or if the look fails.
It only shows what the provider or the agent reported. Without a count
or the size of the model’s window, it leaves the label out.

### Click a button that has just appeared

A click on **Send** counts if the button had been under that point for 0.3
seconds when you pressed. So if a file closes and **Send** appears where
you were about to click, your draft stays and Axio says "Click Send
again." These buttons need the same time, but say nothing: **Send next**,
**Resume**, **Save**, **Save all files**, **Replace**, **Replace all**,
**Archive**, **Decline**, the one that removes a picture, and **Interrupt**
and **Restart** in the terminal.

The time starts again when a button comes to mean something else, for
example another chat, file or picture. It goes on when the button moves
a little and the point you click was on it all along. A click that comes
too early is not kept for later. After one, with any mouse button, the
keyboard is in the conversation, or in the window if no conversation is
showing. Space and Return do none of these things there. Later on, a
click with another mouse button leaves the keyboard where it was. If you
hold the left button and press and release the right one before you let
go, neither of them counts. If you let go of the left one first, that is
a click like any other. Keys and what a screen reader presses don’t need
the 0.3 seconds. Neither does **Save draft…** on the scratchpad, which
only asks where to, or **Stop**, which has [a time of its
own](#choose-what-the-agent-may-do).

A click that [brings Axio back from another app](#ask-about-a-project) does
nothing more on these buttons, because what is under the pointer can have
changed while Axio was behind another window. Only **Decline** and
**Interrupt** take that click too.

### Choose what Return does

Return sends from the message box, and ⇧Return or ⌥Return makes a new line.
On Windows and Linux that is Enter, and Shift+Enter or Alt+Enter. In an
open list Return picks the entry, once for each press. A Return that you
still hold from before picks nothing and follows no link in the
conversation. A Return that comes [right after the list
opened](#return-in-a-list-that-just-opened) picks nothing either. While
you compose a word, as in Japanese, it only finishes that word. Line
breaks that you paste or dictate stay in the text.

Return does nothing in an empty box and while you hold it down. It also
does nothing in the first 0.7 seconds after the keyboard came to the
box, for example from a question that closed or another app, or after
another chat, a recovered draft, dictated words, a picture or the name of
a dropped file came into it, or failed to. So a key meant for something
else sends nothing. If there is a message, Axio says so, and you can
press the key again. On Linux with X11, Axio can't tell a key that you
still hold from before you came back. The first Enter after that sends
nothing and asks you to press it again, unless you typed, deleted or
moved the cursor in between. Shift, Ctrl, Alt and Caps Lock alone don't
count. If you let go of Shift and Enter in the same moment, X11 may not
tell Axio about Enter. The next one is then ignored once, unless you
typed something first. After you held Enter there, a message goes only
0.7 seconds later, because the Enter key of the number pad could still be
down. If you hold both and let go of one, the other can still send after
that, for example if your system waits longer before a key repeats. The
**Send** and **Queue** buttons take Enter and Space the same way.

While Axio still adds a file that you dropped, records you or writes down
what you said, neither key sends, and Axio says what it waits for.

To type new lines with Return instead, choose **Settings → General →
Return key**.
⌘Return or Ctrl+Enter sends either way, once for each press, but not
while you compose a word or write an agent an answer in your own words.
Return in other fields, files and the scratchpad stays as it is. If an earlier version of Axio saves its
preferences, it drops this choice, and Return sends again.

#### Return in a list that just opened

Return does nothing in the first 0.7 seconds after a list appeared, so the
second of two quick presses doesn’t choose an entry you haven’t seen. The
list stays open, and you can press the key again. You don’t have to wait
once you typed something or moved to an entry, or if you opened the list
with its own shortcut, such as ⌘P. A list that appears by itself, for
example the models after Axio looked them up, always takes the 0.7
seconds. So does the question before [a
replacement](search.md#replace-across-files). There, only an entry that
stops something is quicker, such as **Cancel** while Axio sets up a
worktree: once you typed or pressed an arrow key, Return takes it at
once. If the list turns into another one or you choose another filter in
**Activity**, the time starts again. On a Mac, the menu bar isn’t a
shortcut here.

### Add unsaved text to your question

To include an unsaved excerpt, select text in a file and choose
**Add selection** in the file footer or **Add file selection to draft**
from Commands. Axio appends the project-relative file name, starting
line and exact selection. Undo removes it in one step. The whole draft
must fit in 64 KiB. Axio skips likely secrets, but detection is imperfect.
Read the draft before sending.

### Send pictures

Copy a screenshot or another picture and paste it into a project prompt.
You can also drop picture files onto the prompt, click **+** or choose
**Add picture to prompt…** in Commands. If you copied text together with
a picture, as from a spreadsheet, Axio pastes the text.

The pictures wait above the prompt with a small preview, their size and a
button to remove each one. A message takes up to five and needs a few
words as well. Axio reads PNG, JPEG, WebP, BMP and TIFF, and the first
picture of a GIF. Each file can have up to 50 MB and 50 million pixels.

Axio never sends the file itself. It writes a new PNG or JPEG file of at
most 1,568 pixels on the longer side and 1.5 MB, and says **Made smaller**
if yours was larger. Small text in a tall screenshot can get hard to read
that way, so cut out the part that matters. The new file has no camera
data and no location. See-through parts become white. The preview shows
what the model gets, so look for passwords and names in it. Axio cannot
find those in a picture.

The first question in a chat says how many pictures go to which provider.
If Axio does not know that the chosen model reads pictures, it sends
nothing and keeps your draft. That includes models of your own endpoint
and of OpenCode Go. A model of your ChatGPT plan gets pictures if OpenAI
documents that the model of that name reads them.

- The conversation names the pictures of each question with their size.
- Later questions in the chat send the newest pictures again, up to 20 of
  them. They count as input each time. Older ones are left out.
- A message with a picture can't wait in the queue.
- Pictures in a draft stay in this window. A recovery copy keeps the text
  without them, and closing says so.
- Sent pictures stay in Axio's data folder, in `blobs`, readable only by
  you, until you [delete the chat](#delete-a-chat). If the file of one is
  missing later, the chat goes on without it.

### Let a chat search the web

Choose **Web search off** under the prompt or **Search the web in this chat…**
in **Settings → Chat** to let the model use its provider's web search. Axio first says
what that means and [for which chat](#choose-what-the-agent-may-do). The
button then shows **Web search on** until you switch it off or close the
project. A new chat starts without it.

- The model decides when to search and writes the words. They go to your
  provider and can contain something from the chat or your project.
- One message leads to at most 5 searches. With an API key, OpenAI and
  Anthropic charge about $0.01 for each, on top of the tokens. The line
  under the reply counts them.
- With your [ChatGPT plan](settings.md#sign-in-with-chatgpt), searches use up the plan.
  OpenAI does not say how much. They read OpenAI's saved copies of pages,
  which can be out of date. Only Axio counts them there, so within one reply
  it can stop a sixth search only after it has started. The reply then ends
  unfinished, and Axio says why. Opening a page counts as a search too.
  The reply links the pages it cites. They are not listed under each search.
- What a search finds counts as tokens too, and can count again at each
  further step of the same answer. Later messages do not send it again:
  they keep the answer and its links, not the pages.
- Every search shows all its words in the conversation, with links to the
  first three pages it found. **Show all** lists up to 20 with their titles.
  A link asks before it opens. A character that you could not see shows as
  `�`, and `…` marks words cut after 4,000 characters. A page that the model
  opened shows its whole address. A chat you open again shows the words and
  how many pages there were.
- A web page can try to make the model do something. So a chat that works
  without asking cannot search. If you change a chat to **Work without
  asking**, its web search goes off and Axio says so. While search is on,
  Axio also asks before each command that you allowed in the chat.
- If you change from a model on your plan to one with a key, or back, web
  search goes off, because what you agreed to no longer fits.
- If a reply breaks off after a search, Axio does not send your message
  again by itself, since the search was billed. It says so, and the cost
  shows as unknown.
- It works with an OpenAI or Anthropic API key and with your ChatGPT plan.
  On the plan, Axio allows it only for models that OpenAI's documentation
  lists for web search. It does not work with OpenCode Go or your own
  endpoint, and some models or accounts may not offer it.

With an API key this has not been tried with a real provider yet. On the
plan, one search was tried on 30 December 2026, without Axio's own tools.

### Choose what the agent may do

- **Read only** blocks file changes and shell commands. A blocked step
  says so, and **Change what this chat may do** below it opens this choice.
- **Review actions** asks you about each proposal.
- **Work without asking** lets the agent change files in the project
  folder and run commands until the turn ends.

Axio remembers the choice for this chat and for new chats in the same
folder until you close the project. Later prompts then go straight to
the agent. Axio asks again if you change provider or open a saved chat.
To change it, use the button under the prompt or **What this chat may
do…** in Settings. That sends nothing. The question starts with the
chat's name in quotation marks, on one line and shortened if it is long.
Your answer counts for that chat only. If it is no longer on screen when
you answer, or a turn has started in it, nothing changes and Axio says so.

Every question that Axio asks opens inside the window. The keyboard
starts on the button that does nothing, so Return, Space or a key you
hold down gives, sends, closes and deletes nothing. Tab moves to the
other answers, and a short press of Space or Return chooses one. A click
or a key counts for one of them if you press it once the question has
been on screen for a moment. That moment starts again when the question
moves, for example with larger text, and when you come back to the
window, with the keyboard back on the button that does nothing. A Tab
that you hold down moves once. On Linux with X11, the first Tab after you
come back can be one that you still hold, so it moves nothing, and
neither does one within 0.1 seconds of the last. A Tab that moved
nothing, and the next one after it, start the moment again, so you can
see which answer has the keyboard. A double click chooses none, so it
cannot answer two questions in a row. If you press or let go of Space or
Return during a click, neither of the two chooses one. A click anywhere
while one of them is down ends it too. If a question opens while you type
or paste, that doesn't answer it. Escape always cancels. If a screen
reader presses something behind the question, that doesn't answer it
either. It chooses an answer only when you press that answer.

**Work without asking** runs commands with your account permissions.
They can change files outside the project and use the network. Deny rules
in your settings still apply. The turn pauses for you if it wants to
change a file with unsaved edits, and goes on once you save them. Hidden
paths, background processes and commands over one line are refused. A
long change is not, though the agent cannot change files over 8 MiB. One
reply holds up to 256 KiB, so a longer new file takes several changes.
**Review this turn** can undo its file edits but not the effects of its
commands. For work you may want to throw away,
[send the prompt in a new worktree](worktrees.md#send-a-prompt-in-a-new-worktree).

If such a turn has to wait for you and its change is longer than 1 MiB,
**Review part** opens the beginning and says how many lines are not
shown. **Apply…** then asks a second time, because it also applies what
you have not seen.

With **Review actions**:

- A short command or change shows in full above the buttons, and one
  click on **Run once** or **Apply once** approves it. Any other shows
  **Review command** or **Review change** first, which opens the whole
  text and says why. A change then takes one click on **Apply once**. A
  command asks once more after **Run…**, because it cannot be undone.
- The whole text opens first if it does not fit above the buttons or has
  letters outside plain ASCII. So does a command that may run more than
  one, with `;`, `&`, `|`, a backtick, `$(`, `<(` or `>(` anywhere in it,
  or one with two spaces in a row. That includes `cargo test 2>&1` and a
  sign in quotes.
- A click counts if you press the button once the text has been on screen
  for a moment. That moment starts again when you come back to the window,
  answer another question over it or move it, for example with the terminal
  or larger text. A double click, a key you hold down or a press that began
  before that approves nothing, and neither does a click during which you
  press or let go of Space or Return. Nor does letting go of one of them
  after a click somewhere else. The keyboard is in the conversation
  after a click that comes too early, the second of a double click, one that
  brings the window to the front and one with another mouse button. Space
  and Return answer and send nothing there, and a draft stays as it is.
  Click the message box to go on writing. While a request waits, Tab moves
  once for each press, and one that moved nothing starts the moment again,
  as does the next.
- **Apply once** writes the change to disk. Save any unsaved edits to
  that file first. A changed base requires a fresh proposal. Hidden
  paths and links are refused.
- You can only approve a change that you can read in full. The full view
  takes up to 1 MiB of diff. Axio refuses a longer one, asks the agent to
  make it in smaller parts and tells you why it was blocked.
- **Run once** runs the command from the project folder with your
  account permissions. It can read or change other files and use the
  network. The command runs outside the manual terminal. Only
  single-line foreground requests up to 4 KiB are offered. Output can go
  to the provider.
- **Allow in chat…** is for a command that comes back often, such as your
  tests. It shows the whole command and asks once more. After **Allow** the
  command runs, and Axio doesn't ask again when the agent wants it in this
  chat. Only the same text counts, down to the last space. The chat marks
  each such run with **Allowed in this chat**. The command can do something
  else once the files it uses have changed, so read the changes you apply.
  While [web search](#let-a-chat-search-the-web) is on, every command asks.
  To take it back, choose **Ask before every command again** in Commands or
  make a new choice under **What this chat may do…**. It also ends when you
  archive the chat, change provider or close the project, and Axio never
  saves it. File changes always ask.
- **Chat** returns to the conversation without deciding. **Decline**
  skips only that action. **Declined** records your choice. **Blocked**
  identifies a refusal by Axio. A deny rule in your settings also stops a
  command that you allowed in this chat, and an allow rule in your settings
  cannot skip review. **Stop** ends the turn, and the action does not run.
- To suggest an alternative, choose **Decline with note…** (the pen
  where there is little room), also in the command palette. Write one
  line, choose **Review note…** and
  confirm **Decline and send**. Cancel keeps the request pending. The
  action cannot run on that decision. Your provider receives the note
  as part of the tool result and the session keeps it. Avoid secrets.
  Desktop rejects likely credentials, invisible characters and notes
  over 1,024 UTF-8 bytes. Some long paths can trip this check too.
- Command results show their output with [likely secrets
  hidden](#what-is-hidden-in-output). It can miss some. **Finished with
  errors** means a tool failed during the turn, even if a later retry
  succeeded. Check each result.

Axio refuses commands, paths and changes containing invisible formatting
controls, fillers or variation selectors. Even a legitimate emoji can
include a variation selector. For a file change, the step says so and the
agent is asked to write it without them. Check the original text before
making such a change by hand.

Two read-only turns can run in separate chats in the same open project.
Each uses a separate session and can
incur provider charges. A turn that can change files needs the project
to itself until the engine exits. You can type a follow-up while waiting.
**View run** returns to the only running chat. With two turns running,
use **Activity** to choose one.
Click **Stop** to end that turn at once. The partial reply stays, and so
does everything the turn has done. Axio says that the turn is stopping
until it has stopped or you do something else. A click counts once **Stop** has been
there for a moment, and not if it goes on from one on **Send**. So a double
click there does not end the turn it started. The click that brings Axio to
the front counts too, if that turn still runs. A click on **Send** counts
once **Stop** has been gone for a moment, and Axio tells you if it did not.
If you click on after the turn has stopped, that presses no other button.
⌘. or Ctrl+., the menu, and Space or Return on the button ask first. Press
⌘. or Ctrl+. once more to stop the turn, or choose **Stop turn**. Return and
Escape let it go on. Holding the keys down stops nothing. An open list and a
name you are typing in the sidebar stay as they are, so a commit message or a
note is still there afterwards. If **Settings** or **Activity** is open behind
them, they close together with that page. Only a list in front of **Settings**
stays, unless it is Commands. A file that **Quick open** was still looking for
doesn’t open any more.
An action that you or Axio allowed at the same moment then does not run and
shows **Skipped**. One that was already running is ended.
The prompt grows to fit up to eight lines, including wrapped text. It
scrolls sooner if space is tight. **Use prompt again** fills an empty
composer without sending. Undo removes the inserted prompt in one step.
If a follow-up is already in the composer, **Queue draft and reuse prompt**
moves it to this chat’s queue first. A full queue leaves the draft intact.
Queued messages need their own recovery setting to survive closing.

While Axio checks the model before sending, you can still stop or
decline work in another chat. If the check finishes after you switch
chats, edit the prompt or change the model or what the chat may do, Axio
keeps the draft and explains why it did not send. The same holds while Axio
asks before a first message. Sending again ends the send that still waits.
**Outcome unknown** means a tool result never arrived. That can happen
when you stop a turn just after you allowed its action in another window.
Check the project before retrying an action that may have partly run.

A failed turn says why in one line, such as a missing model, sign-in or
an unreachable provider. **Show details** reveals the engine's error
output with credentials, keys, tokens, email addresses and home folder
paths removed, up to 24 lines or 2,000 bytes. Removal relies on
patterns, so read the text before you share it. **Check setup in the
terminal** opens the terminal. On macOS and Linux, Axio types the full
path of its bundled `axio` and `doctor` at an idle prompt, then waits for
you to press Return. The full path matters because your startup files can
put another installed copy first. If this app has a data folder of its own,
the command names that too. If the shell is busy, check again once
it is free. On Windows, type `axio doctor` yourself.

### Insert a file path

In a project prompt, click **@**, press **⇧⌘M** on macOS or
**Ctrl+Shift+M** on Windows and Linux, or choose **Insert file path
into prompt** in Commands. Search by name and press Return or click a
result. Escape cancels. Undo restores the previous text in one step.
The shortcut also works while you edit a file. The path still goes into
the prompt, and Escape takes you back to the file.

You can also type a prefix such as `@mai:2` before using the shortcut.
Choosing `src/main.rs` replaces that prefix with `src/main.rs:2` in
backticks. A selection takes precedence over a prefix. Typing an @
alone never starts a scan.

You can also drop up to 16 files from this project onto the prompt text
area. If all of them are pictures, they [go with the
message](#send-pictures) instead. Desktop inserts their relative paths at
the caret or replaces the selection. It keeps the first occurrence of each
name in drop order. Undo restores the whole selection in one step. If a
file is outside the project, missing, hidden, linked or looks like a
credential, the whole drop is refused. Folders and files under
node_modules, target, build and dist are excluded. If your file manager
does not deliver a drop, use the picker instead.

The picker uses Quick open’s list and filters likely credential names.
Untracked and Git-ignored files may appear. Check the name before
sending. The path is editable text and stays as written if the file
moves. Inserting it does not read the file contents, attach unsaved
edits or send the prompt. Once you send a turn, the agent can read
the saved file. Use **Add selection** for an unsaved excerpt.

## Read a reply

Replies render Markdown, including headings, emphasis, lists, quotes,
tables and code. Select any part of the conversation and copy it with
**⌘C**. **Copy** beside a reply or a code block copies just that text.
The link shows **Copied** until your next action or until that reply
grows. Long code lines wrap. HTML in a reply is shown as text.

Tables follow the column alignment in the reply. If the spacing would
push a row past 80 columns or add more than 80 spaces to a longer row,
Axio leaves just the separators between cells. Rows wrap to fit the chat,
so you may see more lines in a narrow window or with larger text.
Links inside cells work like other links.
Copy a selection to keep the spacing when you paste into a fixed-width
font. **Copy** beside the reply gives you the original Markdown.

The time beside the agent’s name shows how long the turn has been running.
If a reply pauses for two seconds, **Thinking** appears below its last
words or finished step. The line stays the same height, so your place
doesn’t move, also when the turn ends. A question or a running step takes
priority. The label disappears when you stop the turn, the connection
drops or the turn ends.

A turn shows its text and tool steps in the order they arrived, while it
runs and afterwards. Each step has a line that names what it acted on,
such as the file it read or the pattern it searched for, up to 80
characters.

- More than five finished reads and searches in a row share one line,
  such as **Read 9 files, searched 2 times**. Choose **Show** to list
  them. Changes, commands and any step that did not end as **Done** keep
  their own line.
- A command's output belongs to its step. It stays folded behind **Show
  output** if the command succeeded and is open if it failed.
- Output of more than 24 lines or 2,000 bytes shows its first 8 and last
  16 lines, or less if they are long, and says how many lines are left
  out between them. **Show all** opens the rest, up to 2,000 lines and
  64 KB. **Show less** beside the step closes it again.
- A web search shows its words and links up to three of its pages. **Show
  all** lists the others. See [Let a chat search the web](#let-a-chat-search-the-web).
- Likely secrets in output are replaced with `[redacted]`. See
  [what is hidden](#what-is-hidden-in-output).
- Nothing folds while you read further up, select text or use Find. It
  waits until you are back at the end. Opening or closing a line leaves
  the rows above it where they are.
- A turn lists its first 128 steps and says how many more followed.
- Find looks only at output that is open.

A file inside the project is shown as a link. A link to a file in the
project opens it beside the chat. A web link asks first and shows the
full address. Any other link is refused. In the conversation, Tab and
⇧Tab walk its links and Return follows the selected one. VoiceOver
announces when a reply finishes.

### What is hidden in output

Desktop judges a command's whole output before it shortens it. It hides:

- the rest of a line after a name such as `password`, `DB_PASS`, `token`
  or `api_key` with `=` or `:`, also with a space before it, and what
  follows `Bearer` or `Basic`
- the rest of a line after an option such as `--password` or `--token`,
  and after `-u` or `--user` with a `user:password`
- keys and tokens of known services, whole private keys and any word
  with an `@`
- any other run of 32 letters, digits, `_`, `-`, `+`, `/` or `=`, or of
  20 with both letters and digits. That includes hexadecimal keys and
  base64.

These show, because they tell why a command failed:

- a path that starts with `/`, `./`, `../` or `~/`, or ends like a file,
  if nearly all of it is spelled in words. A slash alone is not enough,
  and an address with `://` never counts as a path.
- the 40 digits of a commit straight after the word `commit`
- the name of a test after `::`, if it is made of words
- a line number after the name of a source file, such as
  `src/token.rs:12`, and what a compiler says there after `error:`,
  `warning:`, `note:` or `help:`. The text of that line, as a search shows
  it, stays hidden if the file is named like a secret.
- the missing name after `KeyError:`
- lines that only divide, and spaces, so a marker such as `^^^^` stands
  where it belongs. Your home folder shows as `~`.

What Desktop cannot tell from a secret stays hidden. That can hit a path
with a long number or hash in it. The opposite can happen too. These can
show:

- a short password with no name beside it, or after a name with neither
  `=` nor `:`, since it looks like any other word
- a value on the line after its name
- a key or token that is split over two lines
- a password after an option that does not name it, such as `-p`

### What changed beside a turn

A turn can begin with a quiet line about:

- files that changed since Axio’s last edit. A file is named once, and
  again after Axio has edited it or when one of its own commands may have
  changed it since. If a command of the agent changed the file before, the
  line says that it may have been the command. Click a name to open the
  file.
- the `AGENTS.md` files that Axio follows, in the first turn and when they
  are no longer the same files. If one is too long or cannot be used, a
  warning says what is missing. It comes again when that changes.

When Axio summarizes earlier messages to make room, a line between the
steps says how many tokens they took before and after, or why it did not
work. A saved chat that you open again shows none of these lines for its
earlier turns.

### Keep your place

When you send a message, it stays in view as the reply grows below it,
also when you open the terminal or change the window or text size. Once
the reply fills the space, the chat follows the latest words. A message
taller than the view shows its end, where the reply begins. Scrolling by
hand takes over immediately. A message from the queue leaves you where
you were reading.

Scroll up, press the mouse button or select words to pause following a
reply, even in the paragraph being written. If you were at the end,
following resumes when you release the button and clear the selection.
Scroll up even a little to keep your place instead. Switch chats or projects and
return to the same line and selected words. Desktop keeps your place
in memory while the project stays open. If the text changes, Desktop
checks the words again and drops a selection it can no longer identify.

Choose **Latest** or press ⇧⌘L (Ctrl+Shift+L on Windows and Linux) to
clear the selection, follow the reply again and put the keyboard in the
message box. **New below** means more words have arrived since you
scrolled up. **Needs you** means a question is waiting. Find and open
questions hide the button. While a question is on screen, **Jump to
latest reply** in Commands and its shortcut leave it in view. An action
review opens at its beginning and keeps its selection separate from chat.

If you select words while a saved page or a preview of file edits
loads, the selection stays in place. Choose **Latest** again when
you’re ready to move on.
If you open Find while a saved chat loads, the chat opens in the
background and Find stays with the conversation you were reading.

While you read a chat, confirmations appear in its header and clear at
your next action. One that doesn’t fit there, such as a long sentence in
a narrow window or with large text, gets its own row above the message
box. Errors stay above the message box until you choose **Dismiss**. A
confirmation in the header leaves an open question where it is. In an
empty chat the greeting makes way for these messages. In a small window
or with large text it can lose its logo or go altogether.

## Move a draft to another chat

Open the destination chat once, then return to your unsent prompt. Press
⇧⌘P or Ctrl+Shift+P and choose **Move draft to another chat…**. On wider
windows you can also choose **Move draft…** from the chat title menu.
Only idle, unarchived chats with empty prompts in this project appear.
Type a name or select a row with the arrow keys and press Return. You
can also click a chat. Escape leaves the prompt where it was.

The destination opens with the text and cursor ready for editing. Nothing
is sent. The draft's undo history replaces any undo history in the empty
prompt. Each chat keeps its messages, model settings and queued follow-ups.
To move the text back, repeat the command. Moving a recovered prompt
doesn't extend its expiry. Its recovery copy names a saved chat only
while that chat is on screen and you have chosen to
[open where you left off](recovery.md#open-where-you-left-off).

## Return to a chat

Choose **New chat** to keep a separate draft. If the folder already has
an untouched chat, Axio brings it to the top below any pins and puts the
keyboard in its prompt. Choosing a model, reasoning level or permissions,
or switching on web search, keeps that chat separate. A chat that only
inherited your choices is still untouched.

In an empty prompt, ↑
recalls the last question in this chat. Keep pressing ↑ for older prompts
or ↓ to return to a newer one and then the empty draft. Editing exits
recall. Each step is undoable. Recall uses the last 64 nonempty prompts
from the conversation, collapsing consecutive repeats. For saved history
Axio keeps up to 64 KiB of whole recent questions for recall. Browsing
earlier pages keeps the same recall order.

**Search chats** (⌘K) filters by title, project path and questions in
loaded conversations. Return opens the first matching active chat. If a
question matches, Find selects the text in the conversation. To search
the current project's saved prompts, type a phrase and choose **Search
saved**. The phrase travels to the bundled CLI over a pipe. What you
press right after you open this field, or the one for a chat's name,
never reaches your message. Results
include questions on any branch, even when the title differs. Replies
are excluded. Open a ready result to jump to the first matching question
on the active branch. Find can then step through replies too.

Choose **Include saved replies** for a single search of questions and
replies on the active branch. Results show the speaker and a short
excerpt around the first match. Replies can quote files or command
output. Redaction can miss secrets. Tool records and hidden reasoning
are excluded. Opening a result takes you to its page. Find highlights
matches in visible text. Saved search uses the original Markdown.
A phrase split by markup may only match in Find. Text in a link address
or across a page break
may have no selectable match. Closing the search drops the excerpts.

Use the title menu to pin, rename or archive a chat. Clear a custom
name and choose **Reset** to use the original title again. If Axio can't
use a name, it says why until you save another one, cancel or go
somewhere else. Choose a row
in **Archived chats** to restore it. Archiving leaves the saved session
intact. To remove it from your device, [delete the chat](#delete-a-chat).

Axio keeps these choices for the next launch, for up to 1,024 chats in
each folder. A new chat is included once its first turn has a saved session.
Only the names you enter, pins and archive choices are kept, never unsent
text, generated titles or messages. On macOS and Linux they are private,
unencrypted files in the Axio data folder. On Windows they are encrypted
for your account. Avoid secrets in names. Axio skips some sensitive names
and says so, but cannot detect all of them.

They don't expire. Once a folder has 1,024, the next one replaces the
oldest choice for a chat that Axio can no longer find, or else for one that
is only archived. Names and pins of the other chats are never replaced. To
delete all of them for a project, choose **Delete names and pins…** in Commands or
under **Settings → Projects**, then **Delete**. Open chats keep theirs until you
close the window.

When you open a project, the sidebar shows its open chats, pins, chats
you left open and chats with recovered follow-ups waiting, then the five
newest other saved chats. A project and its worktrees share those five
places. You can keep typing while the list loads. Each project that
[opens again](recovery.md#open-where-you-left-off) gets its own list.

Choose **Show more** to see the full page until you close the project.
Pressing Return moves the keyboard to the first chat that appears.
Search and **Archived chats** show all matches on the page.
A damaged chat is marked **Damaged**. You can still open the others.
If it takes more than a second, the sidebar says **Reading saved chats…**.
If the list fails to load, choose **Saved chats · Try again**.
To include chats started in the terminal, choose **Refresh history** in
Commands or on the full page.
Search by a custom name or open **Archived chats** to find a hidden chat.

Use **Older chats** and **Newer chats** to browse this folder's history
or saved search results in pages of 50. Pins from other pages can add
rows. Open and archived sessions count toward the page size and are
hidden from the saved list. If chats
move between pages, choose **Refresh history** or repeat the search.
Choose a ready chat to read its redacted history and continue it. In a
long chat, use **Show earlier messages** at the top or **Show newer
messages** at the bottom. **Jump to latest** returns to the end when
several newer pages remain. Each page shows its number and the total.
Scrolling through pages leaves your draft alone. A long message that
spans pages appears as plain text with a continuation label.

Use **Find** and Return for questions and replies across pages of the
open chat. Use **Search saved** for questions or **Include saved replies**
for questions and replies across saved chats in this project. Each read checks that the saved
conversation still matches. If another writer changes the earlier
history, Axio keeps the current page. Use **Refresh saved chat** in
the command palette to read the latest saved messages and update prompt
recall. Your draft, queue and chat settings stay in place. This command
is available for a restored chat until an agent turn runs in this window.
After that, preserve your drafts and reopen the project to refresh
the saved history. Chats in use, damaged logs and
newer formats cannot be opened here. Loading history sends no prompt.

To continue in the CLI, choose **Copy session ID** from the title menu and use
`axio --session ID` in the same folder. The CLI uses its own permission
settings when you resume there.

## Delete a chat

Open the chat and choose **… → Delete…**, or **Delete chat…** in Commands.
Axio looks at what the chat holds and asks first. **Keep chat** is the
default. The question names:

- its turns, pictures and saved command output,
- an unsent message and queued follow-ups, which go too,
- the files in which Axio can still undo a change of this chat. It can't
  afterwards. The files in your project stay as they are.

This can't be undone. Axio also forgets the chat's name, pin, draft and
queue copies and its place in the lists of recent and saved chats. A
picture or file version that another chat uses stays. Your provider can
still have a copy of what you sent, and so can your own backups.

Stop a chat that is at work first. If the chat changed after you were
asked, or another program uses it, nothing is deleted. If your computer
stops in the middle, the chat is either still there or gone. A chat that
is still there can have lost its name, pin, draft and queue copies. Axio
removes what is left of one that is gone the next time it starts.

A damaged chat can't be opened here. Delete it with
[`axio sessions delete ID`](../../../README.md#sessions). A name, draft or
queued follow-ups that Axio Desktop keeps for a chat stay when you delete
it that way. If the chat is still open here, **Delete…** clears them.

## Review this turn

After an approved file edit, choose **Review this turn** below the latest
reply or in Commands. The preview shows the net changes from that turn’s
file tools, including new files. It works outside Git too. Inspect the
diff, then choose **Undo file edits…** to see which files Axio will restore
or delete. Cancel leaves them alone. A confirmed undo writes to disk.
It leaves folders, staged changes and command effects alone.

The preview belongs to the latest turn in the open chat. Starting another
turn clears the shortcut. Saved chats opened from history have no undo
button. The preview needs a complete saved record and readable versions
of the files. It accepts up to 32 files, 32 KiB of visible paths and diffs
and a 32 MiB session log. It can show file contents, so review privately.

Save or resolve edits to the same files before undoing. **Refresh**
checks the files again. Axio refuses the group if a file has changed,
a recorded command touched it, a command scan was incomplete, or the
session changed. Each restore is atomic for one file. A disk error or
a concurrent write after the last check can leave a partial result.
Check the files before continuing if Axio cannot verify the outcome.

After a turn writes a file, **Review all changes** in its reply opens a
fresh comparison of all saved files, new ones included, with HEAD. This
can include edits from other sources. The link expires when another turn
starts in that chat.
