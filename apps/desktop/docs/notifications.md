# Notifications

For the state of each chat in the window, see [Check on a running turn](agent-turns.md#check-on-a-running-turn).

## Get a notification when an agent needs you

The system can show a short notification while you look at another app or
another chat. Choose when in **Settings**. All three are off at first:

- **Tell me when an agent needs me**
- **Tell me when an agent fails**, which includes one that was blocked or
  finished with errors
- **Tell me when an agent is done**

Once you leave Axio while an agent works, or choose **Keep working** when
you close it, Axio offers this once at the foot of the window.

A notification says only that an agent needs you, failed or is done. It
never names a project, chat, file or command and never quotes an agent,
because it can lie on a locked screen. News from several agents within two
seconds shares one, such as “2 agents need you”. You get none for the chat
you are looking at, for a turn that somebody stopped, or twice for the same
question or turn. When Axio starts, what a turn did before that is listed in
**Activity** and not told, and what it does from then on is.

Click a notification to open its chat. If the question was answered or the
chat archived meanwhile, or the notification stands for several agents,
**Activity** opens. A click never answers a question or changes a chat. It
also ends nothing that you do in Axio: while Axio asks you something, or you
dictate, search with Find or type in a list, such as a commit message, the
click waits until you are done. If you click several, the last one counts.

On a Mac, a notification goes away once you have answered or seen what it is
about. One for several agents goes with the first of them. Closing Axio
takes away the rest as far as the system allows: macOS gets a moment to do
it, and the next start removes what an Axio that ended abruptly left behind,
unless all three are off by then.

macOS asks whether Axio may show notifications the first time you switch one
on, and never at another time. If you say no, the row reads **Blocked: open
System Settings** and choosing it takes you there. It also says so if you
answer much later or take the permission back. Allow Axio under
Notifications and come back. An app that you build yourself can count as a
new one after each build, so macOS may have to ask again. The row then reads
**Choose again to be asked**.

On Linux, notifications go to your desktop's own service over the session
bus. Axio can't take one back there, and cannot tell if no service listens.
Without a session bus the rows read **Not available**, as they do on a Mac
if Axio does not run as an app.

On Windows, Axio can't show notifications yet. You can't switch one on
there, and the rows are grey and always read **Not available**.

Axio has to be open. Nothing is shown for agents that work on after you
close it. With all three off, Axio looks at no chat for this and asks the
system nothing. It only stays ready to receive a click.

Your choice is saved at once in `desktop/notifications` in Axio's data
folder. **Reset settings…** switches all three off. Axio never
changes a file from a newer version, and replaces a damaged one only when
you choose again. If your choice can't be saved, the row reads **On until
Axio closes**.
