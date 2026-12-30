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

The [window](../../../apps/desktop/src/main.rs) checks which commands can run.
[Changes](../../../apps/desktop/src/changes/commands.rs) handles requests to open
a patch. [Activity](../../../apps/desktop/src/activity.rs) handles requests to
show the next unread chat.

GPUI sends keys and menu commands along the path from the root to the
focused element. If that element is no longer drawn, they stop at the
root, above the app’s own handlers. `keep_keyboard` in
[main.rs](../../../apps/desktop/src/main.rs) runs only when GPUI reports that loss.
It focuses the picker’s field, or else the surface in use, and falls back
to the window’s own container.
