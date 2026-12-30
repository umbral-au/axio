#import <AppKit/AppKit.h>

// Exercise the real change callback without injecting keys into the desktop.
void axio_trial_type(void *view, bool undo) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    NSTextView *text = scroll.documentView;
    [text insertText:undo ? @"!" : @"lagoon" replacementRange:NSMakeRange(NSNotFound, 0)];
    [text breakUndoCoalescing];
    if (undo) [text.undoManager undo];
}

void axio_trial_undo(void *view) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    NSTextView *text = scroll.documentView;
    [text.undoManager undo];
}

void axio_trial_redo(void *view) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    NSTextView *text = scroll.documentView;
    [text.undoManager redo];
}

void axio_trial_select_all(void *view) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    NSTextView *text = scroll.documentView;
    [text selectAll:nil];
}

// Inspect the row at the top of the fixture's own scroll view.
size_t axio_trial_reader(void *view, bool scrollDown) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    NSTextView *text = scroll.documentView;
    NSLayoutManager *layout = text.layoutManager;
    [layout ensureLayoutForTextContainer:text.textContainer];
    if (scrollDown) [text scrollPoint:NSMakePoint(0, 4607)];
    CGFloat y = NSMinY(scroll.contentView.bounds) - text.textContainerOrigin.y;
    NSUInteger index = [layout characterIndexForPoint:NSMakePoint(0, y + 1)
        inTextContainer:text.textContainer fractionOfDistanceBetweenInsertionPoints:NULL];
    return [[text.string substringToIndex:index] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
}

double axio_trial_reply(void *view, bool select, int *selected) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    NSTextView *text = scroll.documentView;
    NSString *phrase = @"Message 048 🪸";
    if (select) {
        NSRange range = [text.string rangeOfString:phrase];
        text.selectedRange = range;
        [text scrollRangeToVisible:range];
    }
    NSRange range = text.selectedRange;
    *selected = !range.length ? 0 : [[text.string substringWithRange:range] isEqual:phrase] ? 1 : -1;
    return scroll.contentView.bounds.origin.y;
}

// How far the last question starts below the top of the view.
double axio_trial_question(void *view) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    NSTextView *text = scroll.documentView;
    NSUInteger at = [text.string rangeOfString:@"You\n" options:NSBackwardsSearch].location;
    NSUInteger glyph = [text.layoutManager glyphIndexForCharacterAtIndex:at];
    NSRect line = [text.layoutManager lineFragmentRectForGlyphAtIndex:glyph effectiveRange:NULL];
    return NSMinY(line) + text.textContainerOrigin.y - NSMinY(scroll.contentView.bounds);
}

// The wheel of somebody who reads, which a hidden window never gets.
void axio_trial_scroll(void *view, double up) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    [scroll.documentView scrollPoint:NSMakePoint(0, NSMinY(scroll.contentView.bounds) - up)];
}

// GPUI moves its native views when a frame is shown, which a trial never does.
void axio_trial_resize(void *view, double width, double height) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    NSSize size = scroll.frame.size;
    [scroll setFrameSize:NSMakeSize(size.width + width, size.height + height)];
}

#import "FileDrag.h"
bool axio_trial_drop(void *view, const char *first, const char *second) {
    NSScrollView *scroll=(__bridge NSScrollView *)view;
    NSArray *names=@[[NSString stringWithUTF8String:first],[NSString stringWithUTF8String:second]];
    NSMutableArray *urls=[NSMutableArray array];
    for (NSString *name in names) {
        [urls addObject:[NSURL fileURLWithPath:name isDirectory:NO].absoluteString];
    }
    return trialFileDrop(scroll.documentView,urls,NSDragOperationCopy);
}
