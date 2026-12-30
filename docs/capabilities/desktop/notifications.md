# Notifications

This acceptance point belongs to [AUT-037](README.md).

- **78.** Tell the user through the system when an agent needs them, failed or
      is done, each only once they switched it on. Ask for the system's
      permission only after that press, and say what to do if it is
      refused. Never name a chat, project, file or command and never repeat
      an agent's words. Say nothing about the chat on screen, a turn
      somebody asked to stop or what a turn had done before Axio followed
      it, and nothing twice. Join what happens within two seconds. With
      every switch off, look at no chat and ask the system nothing. Open
      the chat on a click only while it still is what the notification
      said, and Activity otherwise, but never end anything the user does
      for it, nor change a chat. Take a notification away once something it
      says is over, where the system can.
- **Verification for 78.** [Notification
  tests](../../../apps/desktop/src/activity/notify/tests.rs) go through each rule with
  made-up chats and a made-up clock: once for each question and turn,
  silence for the chat on screen and for a turn that was stopped here or
  elsewhere, several in one, outdated clicks and text without a word from a
  chat with a hostile name. Recovered turns are read from their real files,
  up to where each record ended and past it. With a made-up system they
  cover yes, no and no answer, answers that come late or out of order, a
  permission taken back, that nothing asks without a press, that nothing
  runs with every switch off, a click that has to wait, and the offer. On a
  Mac they also check that a program that is not an app never calls the
  system's notifications, and that the newest look counts. [File
  tests](../../../apps/desktop/src/storage/notifications.rs) cover the saved choice
  and files that are damaged or from a newer version. The [window
  trial](../../../apps/desktop/tests/window/notify.rs) goes from the offer to the
  rows, a late refusal, a notification and a click that waits for typed
  text, a search and a recording, also with a made-up system. No automated
  test shows a real notification or the question from macOS. Windows shows
  none yet.
