# Files and the editor

For how Desktop finds a file or a match, see [project search](search.md).

The [file tree](../../../apps/desktop/src/project/tree.rs) lists names in the
project root and expanded folders. It stores paths relative to that
project. A background refresh walks the same folders from the root,
so a removed folder drops out with its children. A new refresh,
a folder toggle or removing the project cancels delivery of the old
listing. The tree owns no editor text. A buffer stays accessible even
if its path no longer appears in the listing.

[Editor navigation](../../../apps/desktop/src/project/navigation.rs) keeps up to
64 locations per project in memory. A jump records the path, a content
fingerprint and the selection in the editor's own offsets (UTF-16 for
AppKit, UTF-8 for Rust). Back and Forward verify the unsaved buffer or
freshly read file before changing tabs. Closing a file drops its history.
Go to Line works directly on the current buffer without a directory scan.

[Visible file checks](../../../apps/desktop/src/files/refresh.rs) read the active path
off the UI thread. A newer check, a save or a file switch cancels pending
delivery. On return, the window verifies the project and path and reads
the editor directly in case a keystroke is ahead of its notification.
Only an unchanged editable buffer with a stable selection or caret can
take new disk text automatically. A draft keeps its text and undo stack.
In review the new disk text becomes the comparison baseline. Save still
checks the file synchronously before replacing it.

[File commands](../../../apps/desktop/src/project/open_files.rs) preflight all edited files in
the selected project for Save All. Each replacement repeats the single-file
checks. The batch reports partial success if a later replacement fails.
Combining changes compares contiguous line intervals against the original
text. A shared boundary, overlapping edits or missing original prevents
combining. The combined draft uses the usual undoable recovery edit and the
new disk baseline. Only a later save writes it. The
[syntax scanner](../../../apps/desktop/src/syntax.rs) returns bounded ordered UTF-8
ranges. AppKit converts to UTF-16 temporary attributes. The portable pane
colours text runs on a revision change. Wrapping is a window preference.
