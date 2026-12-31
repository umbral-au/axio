# Agent turns

To get an alert when a turn needs you, see [Notifications](notifications.md).

## Check on a running turn

A chat has one state, with the same mark and word in the sidebar, in
**Activity** and in Commands. If several are true, the first in this list
shows, and a screen reader hears them all:

| State | Mark | Meaning |
| --- | --- | --- |
| **Needs you** | filled circle | An agent waits for your answer |
| **Failed**, **Errors** or **Blocked** | square | How the last turn ended, and you have not seen it |
| **Done**, **Stopped** or **Declined** | filled circle | The same for a turn with no problem to solve |
| **New** | filled circle | Something else you have not seen, such as a queued message that was not sent |
| **Can’t tell** | empty circle | Another version of Axio ran the turn, so this one cannot read it. Or Axio could not check whether the turn, or all that another agent started, has ended |
| **Running** | filled circle | An agent is at work |
| **Waiting** | empty circle | The next queued message goes once the folder is free |
| **Draft** or **2 queued** | none | Your own words that are not sent |

Once you have seen how a turn ended, a finished one shows nothing. Any
other keeps its word in grey, without a mark.

Open **Activity** (⇧⌘A) from the sidebar or from Commands to see the
latest agent turn in each open, unarchived chat across this window. It is
a page in place of the chat, with one list in groups: **Needs you**,
**Can’t tell**, **Failed**, **Running**, **Waiting** and **Done**. A group
without chats is left out, except that the page always says whether
anything needs you. In each group, unread results come first and then the
newest turns. A row names the chat, its project, the time of the turn and
what else is known, never the text of a draft or a queued message.

Move with the arrow keys, Home and End, and press Return to open a chat.
You answer a question in its chat, not on the page. Press Escape or ⇧⌘A
again to close the page. The chat, its draft and the open panes are as you
left them, and the keyboard goes back to where it was. While the page is
open, ⌘Return doesn’t send the draft behind it. It only closes the page.

The sidebar shows the most urgent count, also for collapsed projects.
Press ⌥⌘A (Ctrl+Alt+A) to cycle directly through pending proposals. This
only opens a preview. Approving or declining still takes a separate action.

To search, choose **Search…** on the page or press ⌘F there. Filter by
**Running**, **Needs you**, **Unread**, **Failed** or **Queued**, or use the
Activity commands in the command palette. Running includes turns
waiting for review, but none that Axio can’t read. Failed shows chats
whose latest turn failed, was blocked or finished with errors, even after
you read the result. Stopping a turn or declining a request keeps it out
of Failed. Results are in the order of the table above.
Search for a phrase in the project name or chat title, then press Return
to open that chat. Changing filters keeps your search. These results stay
in order as statuses update. Both lists show elapsed time and what a running
turn does. After 15 seconds without an engine event they also show how
long the turn has been quiet. A quiet turn may still be working.
Press ⌥⌘U (Ctrl+Alt+U) to jump to the next unread reply, including
in a collapsed project. Returning to the chat clears its unread mark.
**Stop** ends only the turn of the chat on screen. See
[how a click or a key stops it](chats.md#choose-what-the-agent-may-do).

The window title counts chats with unread results or pending reviews
without including names or text. A collapsed project also shows how
many unread turns failed or were blocked, and how many messages its other
chats have queued. When the window is inactive, Axio asks the desktop to
draw attention to new reviews and unread results. The signal depends on
your window manager. Switch off **Signal background reviews and replies**
in Settings to keep just the counts.

## Keep agents working after you quit

Close the window or quit while agents work, and Axio lists them with their
projects and asks what to do. With more than eight it names eight and
counts the rest. Your answer covers all of them:

- **Keep working** lets each turn finish after Axio closes.
- **Stop them** ends each turn now and saves its chat.
- **Cancel** keeps Axio open and changes nothing.

Axio asks each time. If you would lose unsaved work, it asks about that
first. Open terminals always stop. With **Keep working**, Axio first reads
what your agents have written so far. If that takes longer than about a
second, it stays open and your agents go on as before. Try again in a
moment.

If Axio cannot pass on your stop, for example because the disk is full, it
says so and stays open. The agent may still be running then, and its question
still waits for you. From then on Axio answers nothing for you, not even in a
turn that works without asking. Make room and stop it again. If this happens
to several turns, one line names them all. Each leaves the line as soon as a
stop or an answer gets through to it, or when it ends.

If it fails once more when you close Axio, you can choose **Close anyway**.
The agents that this question names may then keep working. After **Stop
them** no queued message follows one of these turns by itself, also if Axio
stays open.

While Axio is closed:

- **Read only** turns run to the end.
- **Review actions** turns stop at their next proposal and wait, for as
  long as it takes. Nothing is approved because nobody answered.
- **Work without asking** turns go on changing files and running
  commands. Your deny rules and the limit on requests still apply. A
  question that was open when you closed Axio still waits for you, also
  after the next launch. Axio no longer knows about unsaved edits in your
  open files, so save them first. If a turn changes a file that has a
  recovery copy, the file on disk and the copy both stay, and opening the
  copy shows the conflict.
- Queued messages are not sent.
- Nothing appears on screen, not even a
  [notification](notifications.md#get-a-notification-when-an-agent-needs-you), and Axio
  does not keep the computer awake.

The next launch opens **Activity** with every turn that went on or ended
meanwhile: finished, waiting for your answer, stopped, or cut off. If the
chat on screen already asks you something, Axio leaves it there and only
says what happened. The list includes a turn that ended while Axio was
still asking you. A turn that was cut off during an action says that it may
have partly run. Axio never runs it again by itself. Choose a turn to open
its project and chat. Earlier messages in that chat appear once the turn
ends.

If Axio crashes or is forced to quit, nobody has chosen what happens next.
A turn that works without asking then finishes its reply and waits before
its next change. The next launch says so. Choose **Go on without asking**
or **Stop** in its chat. Going on counts from the next question. One that
already waits comes to the front and still needs your answer. A click that
only [brings Axio back from another app](chats.md#ask-about-a-project) does
not let the turn go on.

Logging out or restarting the computer ends every turn, including one
you left working. If the system ends Axio without giving it time to ask,
its agents stop too. The next launch lists them.

In a terminal, `axio runs` lists these turns and `axio runs stop ID`
stops one, whether or not Axio is open. You answer questions only here.

On Windows this passes the automated tests, but nobody has tried it by
hand yet. There an agent can end with Axio if the program that started
Axio ends its children too, and one that ends with a log-out may not save
its result. Stop your agents before you quit if their work matters.

After an update, a turn that is still working stays on the version that
started it. If the new version cannot read it, Axio says so and can only
stop it.

Sometimes Axio cannot check whether a turn from an earlier window has
ended, for example after its files were moved or copied. It then keeps
looking, deletes nothing and does not say that the turn ended. You can
still stop the turn or quit. A few seconds after you stop it, the chat says
**May still be working**. Check the project before you send another
message. The next launch lists the turn again.

Each turn keeps its prompt, events and answers in `runs` under the Axio
data folder until Axio has shown the result. On macOS and Linux only your
account can open it. Axio does not check that on Windows. It is
**unencrypted text**. File tools cannot reach it. A command
you allowed could, and so approve a later action without you.

## Read a turn of another agent

Axio can run another coding agent on your computer, such as Claude Code or
Codex. Desktop cannot start such a turn yet. It shows one that runs in a
chat, also after you quit and open Axio again.

Axio turns off your Claude Code hooks in every mode, because a hook could
allow something without asking you. Your organisation’s managed hooks can
still run. Axio skips the project’s Claude Code settings.

In **Read only**, Claude Code gets no commands, edits, helpers, external
tool servers, web search or web fetch. Claude Code keeps to these limits
itself.

Codex warnings, including warnings about settings, appear in quotes beside
the reply. Axio shows up to five different warnings and says if more came.

The agent's own name stands above its reply. Its steps have the same words
as Axio's own, so **Read file**, **File change** and **Command** mean the
same for every agent. Beside that, you see:

- **Its plan**, as one line above the message box, such as "Plan · 3 of 7".
  Press the line to list the steps. Tab reaches a long list, and the arrow
  keys scroll it. After the turn the plan stays in the conversation. A plan
  is only information, and you cannot edit it.
- **Its helpers.** What a helper does never mixes with the agent's own
  steps. One line has the helper's name and shows or hides its steps.
- **Places outside the folder** that a step names. Axio knows only what the
  agent tells and what a command names. It is no lock.
- **What still runs** after the reply, with **Stop**. The turn ends only
  when that work has ended. If Axio can’t tell whether all of it has, the
  chat says **Can’t tell** and not **Done**.
- **Usage and limits** as the agent tells them. Axio adds nothing up, and it
  shows a limit from 80 percent on.
- **What came of a message** you sent it. "Delivered to" means the agent
  took it. "Didn’t arrive" stands there only if that is certain.

If the agent says nothing for two minutes, Axio says so. A long command can
be silent, so that alone does not mean anything went wrong.

A turn that fails names the cause and what to do next. "Nothing was sent"
stands there only with the proof for it.

On macOS and Linux, **A command of this agent may still be running** stands
there if the turn ended without a result, for example because Axio had to end
it by force. A command that the agent started, such as a test run or a
server, can go on then. Axio does not know which one. Look for it in
Activity Monitor or with `ps`, and end it there if you don't want it. After a
restart of the computer nothing of it runs any more.

What the agent writes is untrusted. Axio removes hidden characters, cuts long
names and shows the text only as text. A turn from a newer version of Axio
may need something this one does not know. Axio then shows what it can and
lets you stop it.

## Answer what another agent asks

Such an agent asks before it acts if the chat is set to **Review actions**.
The question stands above the message box, like one of Axio's own, with
these differences:

- It says who asks: the agent, or one of its helpers by name.
- It shows exactly what would run or change. Each line of a command with
  several has a number in front, so a line that wraps does not pass for
  two. What is too long for the space above the buttons opens in full first.
- It names the folder in which a command runs. If the agent does not say
  which that is, the question tells you so.
- "Its reason" is what the agent says about it. Axio did not check it.
- A line in the warning colour names places outside the folder. If there is
  none, that is no promise: a command can reach more than it names.
- **Run once** or **Allow once** counts for this one time. From the full
  view, everything but a change to files asks a second time.
- If not all of it can be shown, you can only decline it. That includes the
  folder and every place outside it that the agent names.
- **Decline with note…** is there only if the agent takes a note with a no.
  Where there is little room it is a pen.
- **Allow in chat…** is there only for a command that names nothing outside
  the folder and says where it runs. It then runs without a question only if
  the text, the folder, the agent and the helper are the same.
- A change waits while a file that it names has unsaved edits.
- If the agent asks for something that it has begun with or was refused, the
  question says "This may already have run in part." An earlier **Allow in
  chat…** does not answer that one, and a no does not undo what ran.
- Beside each command of Codex, Axio says that Codex may run it outside its
  sandbox. Codex does not say for which commands that is so.

The agent goes on with other work while a question is open. The step that the
question is about says **waiting for your answer**. If the agent no longer
needs the answer, the question goes away and the conversation says so. No
question takes the keyboard from what you type, and time never answers one.

The buttons of a question go with it. If the keyboard was on one of them, it
moves to the conversation, where the next Return sends nothing, answers nothing,
changes no open file, runs nothing in the terminal and opens no link. That is also
so after you allow, decline or answer with a key or a screen reader, or if the
question went while you had a list or Activity open. Only if you answer with a
click of the mouse do you go on writing in the message box, where Return waits a
moment before it sends. A click
that answers nothing, such as **Cancel** when Axio asks before a stop, leaves
the keyboard in the conversation.

A chat that works without asking allows these actions itself, but never a
second try. A question that says "This may already have run in part." always
waits for you, also after Axio was closed and after **Go on without asking**.
If you declined an action, or the agent took its question back, and it asks
for the same again in that turn, the question waits for you as well. That is
also so if your yes came too late, and for a command that you allowed in the
chat. A no to that command takes the permission back. Once a turn has to
stop, no answer counts any more.

## Answer another agent’s questions

An agent can ask up to four questions at once. They appear above the buttons
in the message box. Your draft stays where it is.

- Click a choice or use **1** to **8** while the choices have the keyboard.
  A number counts once the question has been on screen for 0.7 seconds.
  Squares let you choose several options. Circles let you choose one.
- Where the agent accepts your own words, you can write up to 4,096 bytes.
  Axio refuses likely credentials and hidden characters.
- **Next** and **Back** move between questions and keep your answers.
  Pressing Return in the answer field goes to the next question.
  **Send answers** sends them all at once.
- **Don’t answer** tells the agent you won’t answer these questions. Axio
  leaves the decision to you even when the chat works without asking.
- If there is too little room, **Answer…** closes the terminal and Find.

The conversation shows your answers. If the agent withdrew a question
before your answer arrived, you’ll see **Didn’t arrive**. The saved chat
omits the questions and answers. If you quit with a question open, it waits
for you, but you lose any answers you haven’t sent.

## Come back to a turn of another agent

If you let the turn go on when you quit, the next launch lists it like any
other. What happened in the meantime stands in its chat, and a question that
waits is still there. You can answer it or stop the turn.

- A question that waits for you is never answered because Axio was closed.
- An earlier no still counts. If the agent asks for the same again in that
  turn, the question waits for you.
- Choices and words you had not sent are gone. The question has them empty.
- What the chat said before that turn appears once the turn has ended. All
  saved messages stay visible, so the turn can stand there twice.
- A saved chat keeps the agent's name above its replies. It says which of
  your messages did not arrive, or that nobody knows. Its steps are plain
  lines there, without the plan and the limits.
