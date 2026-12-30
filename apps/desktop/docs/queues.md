# Follow-up messages

To check how the current turn is going, see [Agent turns](agent-turns.md).

## Queue follow-ups

While a turn runs, write the next prompt and choose **Queue**, or press
[the key that sends](chats.md#choose-what-return-does), which queues while
this chat works. Axio sends it when the turn finishes, then sends the rest in order, one per
turn. This goes on while you work in another chat or project, and your
current draft stays where it is. Each message uses the model and
permission set for its chat at that moment.

The queue pauses when a turn fails, you stop it or an action is declined
or blocked. It also pauses if Axio cannot tell whether an action ran, or
if a message cannot be sent. A tool error that the agent worked past does
not pause it. Messages wait while an action needs your review, a dialog
is open or another turn is using the folder.

**Pause** or **Stop** keeps back a message that is waiting or about to
send. Choose **Send next** beside the prompt to start a paused queue, or
**Send next queued follow-up** in the command palette. The row shows
whether the queue is paused. After a pause, the next turn you send that
finishes also starts it again. If the chat has not yet asked what the
agent may do, **Send next** asks first.

The command palette also offers **Queue follow-up in this chat** while
idle. That message waits for the chat’s next turn or **Send next**. If a
turn in another chat is using the folder, it goes once the folder is free.

Keep up to eight prompts per chat, each up to 64 KiB. **Load next**
returns the first to an empty composer for editing. The rest wait until
you send that message, or queue it again to put it back in its place.
Clearing it pauses the queue.

To choose another, click the queued count or open **Review queued
follow-ups**. Search within this chat’s queue and select a message.
Return loads it into an empty composer. **Make next** (Shift+Enter)
moves it to the front and leaves your draft alone. To discard one follow-up, select **Remove…**
(⇧⌘⌫ on macOS or Ctrl+Shift+Delete elsewhere) and confirm. Axio checks
the selection again and keeps the message if it cannot update queue
recovery. Finish the queue before archiving the chat.

Queues stay in this window by default. To keep copies for this project,
choose **Settings → Projects → Follow-up recovery… → Keep follow-ups**. This choice
is separate from draft recovery. Axio updates the copy when you queue,
reorder, remove or load a message, and before it sends one. A draft
copied before queueing can remain in the previous draft snapshot until
the next successful save.

When you reopen a project, choose **Recover follow-ups…**. Each queue
returns to its saved chat when that chat opens. The sidebar shows
the queued count beside each available matching chat. Settings
shows how many follow-ups are still waiting. Unsaved chats get
separate new chats. **Open in new chats** can recover pending messages
if the original saved chat is unavailable. Axio keeps the current draft.
A queue with recovered messages stays paused until you choose **Send
next**. If adding older messages would
exceed eight, make space before trying again.

Copies use the [same storage protections](recovery.md#opt-in-to-project-recovery)
under `desktop/queues`. Each expires seven days after queueing. Reordering
does not extend that time. Check Settings for skipped items or save
failures. Secret detection can miss sensitive text. With both recovery
options on, Axio saves a loaded draft before removing its queue copy.
If the draft cannot be saved, the message stays in the queue. With draft
recovery off, loading removes the queue copy and keeps the text in memory.
**Turn off and delete** removes queue copies and keeps open queues.
