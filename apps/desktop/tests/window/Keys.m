// Keys for `real_return.rs`. Each press goes into the app's own queue, so
// AppKit hands it on as it does with one from a keyboard: to the shortcuts,
// the view that has the keyboard and the input method.
#import <AppKit/AppKit.h>

static int arrived;
static NSString *receiver;

static NSTextView *box(void *view) { return ((__bridge NSScrollView *)view).documentView; }

// Counts the presses that AppKit hands on, and says who has the keyboard then.
void axio_keys_watch(void) {
    static id watching;
    if (watching) return;
    watching = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
        handler:^NSEvent *(NSEvent *event) {
            arrived++;
            // The box and the field of a list are of one class, but not of one name.
            NSResponder *first = NSApp.keyWindow.firstResponder;
            NSString *name = [first isKindOfClass:NSView.class]
                ? ((NSView *)first).accessibilityLabel : nil;
            receiver = [NSString stringWithFormat:@"%@ “%@”", first.className, name ?: @""];
            return event;
        }];
}

int axio_keys_arrived(void) { return arrived; }

const char *axio_keys_receiver(void) { return (receiver ?: @"nobody").UTF8String; }

bool axio_keys_post(const char *characters, const char *plain, uint16_t code, uint64_t held,
                    bool down, bool repeat) {
    NSWindow *window = NSApp.keyWindow;
    NSEvent *event = !window ? nil : [NSEvent
        keyEventWithType:down ? NSEventTypeKeyDown : NSEventTypeKeyUp
        location:NSZeroPoint modifierFlags:(NSEventModifierFlags)held
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
        context:nil characters:@(characters) charactersIgnoringModifiers:@(plain)
        isARepeat:repeat keyCode:code];
    if (event) [NSApp postEvent:event atStart:NO];
    return event != nil;
}

// Puts `text` in place of everything in the box, as typing would.
void axio_keys_write(void *view, const char *text) {
    if (box(view).hasMarkedText) [box(view) unmarkText];
    [box(view) insertText:@(text) replacementRange:NSMakeRange(0, box(view).string.length)];
    [box(view) breakUndoCoalescing];
}

// What an input method does with a word that is still being composed.
void axio_keys_mark(void *view, const char *text) {
    [box(view) setMarkedText:@(text) selectedRange:NSMakeRange(@(text).length, 0)
            replacementRange:NSMakeRange(NSNotFound, 0)];
}

bool axio_keys_marked(void *view) { return box(view).hasMarkedText; }

// What it does once the word is finished.
void axio_keys_unmark(void *view) { [box(view) unmarkText]; }
