# Terminal tabs and shells

For the controls in the window, see [the terminal guide](../../../apps/desktop/docs/terminal.md).

Each project owns up to four [terminal tabs](../../../apps/desktop/src/terminal/tabs.rs).
A tab keeps its name in memory and owns one [shell](../../../apps/desktop/src/terminal/session.rs).
A split records two shell IDs in display order. Restart replaces the ID on
the same side and invalidates commands for the previous shell. Both panes
drain output and can scroll independently. Only the selected grid handles
keys, composition and selection. A marked repeat goes to the shell only if
that tab received the last press of that key. The tab forgets the key once
`send_keys` writes text that came without one, such as a paste, or once a
command, a drawn frame or a switch to another app shows that the keyboard
went elsewhere.

X11 does not mark repeats. There the window checks only whether Return was
pressed anew. Any other key that is held counts as a new press, also Ctrl+J
that is held since it opened the terminal, which can submit a line. If the
window came back with Return possibly held down, the tab accepts it unless
`put_command` typed a command there, for the setup check or to sign in to
an agent. That command waits for a fresh Return even after an edit. Once
Return goes through, the tab takes keys as usual. The sign-in to GitHub
writes to a new tab directly and does not wait.

The [pane layout](../../../apps/desktop/src/terminal/panes.rs)
falls back to one grid below 36 columns per side.
macOS and Linux use a pseudoterminal with the user's login shell, or a
clean zsh or Bash if the user turns startup files off. Both start from a
cleared environment. Only the login shell gets the user's SSH agent. The [shell lookup](../../../apps/desktop/src/shell.rs) also
supplies PATH to agent turns and confirmed Git writes when the app
inherits only system folders. It runs once on its own thread and takes
nothing else from the shell. [Windows](../../../apps/desktop/src/terminal/session/windows.rs)
uses ConPTY with cmd.exe. All three use vt100 for the screen. Terminal output and
unsaved buffers stay out of agent prompts unless the user adds them.
