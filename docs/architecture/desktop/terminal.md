# Terminal tabs and shells

For the controls in the window, see [the terminal guide](../../../apps/desktop/docs/terminal.md).

Each project owns up to four [terminal tabs](../../../apps/desktop/src/terminal/tabs.rs).
A tab keeps its name in memory and owns one [shell](../../../apps/desktop/src/terminal/session.rs).
A split records two shell IDs in display order. Restart replaces the ID on
the same side and invalidates commands for the previous shell. Both panes
drain output and can scroll independently. Only the selected grid handles
keys, composition and selection. A repeat goes to the shell only if that
tab received the last press of that key. The tab forgets the key once text
arrives without one, such as a paste, or something else takes the keyboard.
On X11 the window also checks whether Return was pressed anew, since
repeats can arrive unmarked. If the window came back with Return possibly
held down, the tab accepts it unless Axio typed a command there for setup
or sign-in. That command waits for a fresh Return even after an edit. Once
Return goes through, the tab takes keys as usual.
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
