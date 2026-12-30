# Project search and Quick Open

For navigation after a file opens, see [the editor](editor.md).

[Project search](../../../apps/desktop/src/picker/search.rs) includes open edits.
It runs locally and bounds both the directory walk and the text it reads.
Opening a result keeps one query and up to 80 locations with content
fingerprints per project in memory. The picker drops its previews on
close and accepts clicks only from the current scan. Stepping across
files checks the selected buffer or the freshly read disk text before
changing tabs. A stale result reopens the search without moving the
editor. Quick Open orders open files by recent visits separately from
the tab strip. Its [filename ranking](../../../apps/desktop/src/picker/quick.rs)
prefers exact paths and word starts and keeps recent order for ties.
The background walk preserves manual selection by entry
identity when it appends more candidates. Neither list is saved.
