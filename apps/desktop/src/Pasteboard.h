#pragma once
#import <AppKit/AppKit.h>

extern bool axio_names_picture(const char *path);

static BOOL fileDrag(id<NSDraggingInfo> info) {
    NSArray *types=info.draggingPasteboard.types;
    return [types containsObject:NSPasteboardTypeFileURL] ||
        [types containsObject:@"NSFilenamesPboardType"] ||
        [types containsObject:@"com.apple.pasteboard.promised-file-url"] ||
        [types containsObject:@"com.apple.NSFilePromiseItemMetaData"];
}

// Whether a paste is for the app to read as pictures. Text goes first, but a
// copied file also brings its name as text.
static BOOL holdsPictures(NSPasteboard *board) {
    NSArray<NSPasteboardItem *> *items=board.pasteboardItems;
    NSUInteger files=0;
    for (NSPasteboardItem *item in items) {
        NSString *name=[item stringForType:NSPasteboardTypeFileURL];
        if (!name) continue;
        NSString *path=[NSURL URLWithString:name].path;
        if (!path || !axio_names_picture(path.fileSystemRepresentation)) return NO;
        files++;
    }
    if (files) return files==items.count;
    return ![board availableTypeFromArray:@[NSPasteboardTypeString]] &&
        [board canReadItemWithDataConformingToTypes:@[@"public.image"]];
}
