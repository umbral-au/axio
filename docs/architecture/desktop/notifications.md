# Desktop notifications

See also [the choices in Settings](../../../apps/desktop/docs/notifications.md).

While Desktop is open, it can [notify the user](../../../apps/desktop/src/activity/notify.rs)
about a turn. The [watch](../../../apps/desktop/src/activity/notify/watch.rs) compares each
chat's state with the last look and gets no text of a chat, so none can
reach a notification. GPUI shows it. On macOS GPUI would ask for the
permission with the first notification, so [Desktop asks
itself](../../../apps/desktop/src/Notify.m) after a press in Settings and shows
nothing before the answer. It takes clicks from launch on, as one can have
started it, and that asks for nothing. macOS ends a program that calls its
notifications without being an app, so Desktop checks that first.
