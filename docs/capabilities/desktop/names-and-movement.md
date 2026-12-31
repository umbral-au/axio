# Names and movement

This capability belongs to [AUT-037](README.md).

- **Names.** Show the name of a control and the keys that do the same after a
  short wait, beside the control and inside the window. Name a key only if it
  works where the keyboard is. A button with a text has this only for its keys.
  Say the same name to a screen reader. A label without a command can say more
  in the same way. Send says which key sends and which makes a new line in the
  message box, but shows that only while the box is empty, so that nothing
  covers a draft before it goes.
  Show nothing over a request or a question, and end with a press, scrolling or
  another chat.
- **Movement.** Slide the sidebar within about 120 ms. Count a click at once,
  and give the page and the terminal their final size in the first frame. A
  click on the sidebar on its way out reaches nothing under it. Move nothing
  while a request or a question waits, or when the system asks for less motion.
- **Status.** Implemented on macOS, Linux and Windows. Linux has no setting for
  less motion that Axio can read, so nothing moves there.
- **Verification.** The [window
  trial](../../../apps/desktop/tests/window/names.rs) uses real presses and
  keys: the place, the name and the keys of a tip, what ends it, a question that
  comes under one, a request that has none, and clicks while the sidebar moves. [Key
  tests](../../../apps/desktop/src/keys/shown.rs) press the keys shown for every
  command in five places and check that they run it there. A [source
  check](../../../apps/desktop/src/ui/buttons.rs) finds a button without a tip
  that shows only a picture or whose command has a key. A [trial on
  macOS](../../../apps/desktop/tests/window/reopen.rs) reads the name and the
  keys of three buttons as a screen reader gets them. The settings for less
  motion have no automated test.
