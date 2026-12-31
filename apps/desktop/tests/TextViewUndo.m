#import "../src/TextView.m"
#import "window/FileDrag.h"
#import <objc/runtime.h>

// Route menu actions to the test window without bringing it on screen.
@interface TestApplication : NSApplication
@property(nonatomic, weak) NSWindow *testWindow;
@end
@implementation TestApplication
- (NSWindow *)keyWindow { return self.testWindow ?: [super keyWindow]; }
@end

void axio_text_changed(void *context, bool edited) {}
bool axio_names_picture(const char *path) { return strstr(path,".png")!=NULL; }

static const char *const names[] = {
    [0] = "Draft",
    [1] = "File editor",
    [2] = "Review edits",
    [3] = "Agent prompt",
    [4] = "Search chats",
    [5] = "Chat name",
    [6] = "Find",
    [7] = "File name or path, optional line and column",
    [8] = "Search commands",
    [9] = "Terminal output",
    [10] = "Search activity",
    [11] = "Replace with",
    [12] = "Find text in project",
    [13] = "Conversation", // The transcript has its own view.
    [14] = "New file path",
    [15] = "Search settings",
    [16] = "Search changed lines",
    [17] = "Line and optional column",
    [18] = "Search keyboard shortcuts",
    [19] = "Search queued follow-ups",
    [20] = "New folder path",
    [21] = "New path for this file",
    [22] = "Search choices for this chat",
    [23] = "Search symbols in this file",
    [24] = "Branch, folder or commit",
    [25] = "Note for the agent",
    [26] = "Local branch",
    [27] = "New branch name",
    [28] = "Commit message",
    [29] = "Terminal name",
    [30] = "Commit title, date or ID",
    [31] = "Dictation words",
    [32] = "Pull request title",
    [33] = "Pull request text",
    [34] = "What new worktrees get",
    [35] = "Search choices for this set-up",
    [36] = "Your own words",
    [37] = "Search recent projects",
};

static void load(void *view, const char *value, int mode, const char *key) {
    axio_text_set(view, value, strlen(value), mode, names[mode], strlen(names[mode]), strlen(value), key);
}

static void enterText(void *view, NSString *value) {
    axio_text_focus(view);
    AxioTextView *text = textView(view);
    [text insertText:value replacementRange:NSMakeRange(NSNotFound, 0)];
    [text breakUndoCoalescing];
    // Finish this event without spinning an interactive application loop.
    if (text.undoManager.groupingLevel) [text.undoManager endUndoGrouping];
}

static void expect(BOOL condition, const char *message) {
    if (!condition) {
        fprintf(stderr, "TextViewUndo: %s\n", message);
        exit(1);
    }
}

static void checkNames(void) {
    void *view = axio_text_create(NULL);
    for (int mode = 0; mode < sizeof(names) / sizeof(names[0]); mode++) {
        if (mode == 13) continue;
        load(view, "", mode, "");
        expect([textView(view).accessibilityLabel isEqualToString:@(names[mode])], names[mode]);
        if (mode == 31) expect(textView(view).field, "Dictation words takes one line");
    }
    axio_text_set(view, "", 0, 31, "Sea 🪸 extra", strlen("Sea 🪸"), 0, "");
    expect([textView(view).accessibilityLabel isEqualToString:@"Sea 🪸"] && textView(view).field,
           "the supplied name and byte count are independent of the field number");
    axio_text_release(view);
}

static BOOL shows(void *view, NSString *value) {
    return [textView(view).string isEqualToString:value];
}

static void undo(void *view) {
    axio_text_focus(view);
    axio_text_history(false);
}

static void redo(void *view) {
    axio_text_focus(view);
    axio_text_history(true);
}

// The app's window draws under its own title bar. The app adds a view to a
// hidden box that clips it, then gives both their place in one frame.
static NSWindow *appWindow(void) {
    return [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 1180, 774)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskFullSizeContentView
        backing:NSBackingStoreBuffered defer:NO];
}

static NSView *attach(void *view, NSWindow *window) {
    NSView *box = [NSView new];
    box.clipsToBounds = YES;
    box.hidden = YES;
    [box addSubview:(__bridge NSView *)view];
    [window.contentView addSubview:box];
    return box;
}

// `top` is the distance from the top of the window.
static void place(void *view, NSView *box, CGFloat top, NSSize size) {
    box.frame = NSMakeRect(700, 774 - top - size.height, size.width, size.height);
    ((__bridge NSView *)view).frame = NSMakeRect(0, 0, size.width, size.height);
    box.hidden = NO;
    [box.window.contentView layoutSubtreeIfNeeded];
}

// Where the first line starts, from the top of what somebody sees of the view.
static CGFloat lineTop(void *view) {
    NSScrollView *pane = (__bridge NSScrollView *)view;
    AxioTextView *text = textView(view);
    return [pane convertPoint:NSMakePoint(0, text.textContainerOrigin.y) fromView:text].y;
}

// What a picture of a view shows: the first and last row with ink, in points
// from the top, the darkest and brightest green, and the brightest of each row.
typedef struct {
    NSPoint rows;
    CGFloat scale, dark, bright;
    NSArray<NSNumber *> *most;
} Ink;

// A row counts by the brightness of its own text: the edge of a grey letter is
// darker than the edge of a white one that stands in the same place. Without
// any words there is no such row.
static Ink inkOf(NSView *pane) {
    NSBitmapImageRep *image = [pane bitmapImageRepForCachingDisplayInRect:pane.bounds];
    [pane cacheDisplayInRect:pane.bounds toBitmapImageRep:image];
    CGFloat scale = image.pixelsHigh / pane.bounds.size.height, dark = 1, bright = 0;
    NSMutableArray<NSNumber *> *most = [NSMutableArray new];
    for (NSInteger y = 0; y < image.pixelsHigh; y++) {
        CGFloat row = 0;
        for (NSInteger x = 0; x < image.pixelsWide; x++) {
            CGFloat green = [image colorAtX:x y:y].greenComponent;
            dark = MIN(dark, green);
            row = MAX(row, green);
        }
        [most addObject:@(row)];
        bright = MAX(bright, row);
    }
    Ink ink = {NSMakePoint(-1, -1), scale, dark, bright, most};
    if (bright < .4) return ink;
    for (NSInteger y = 0; y < image.pixelsHigh; y++) {
        if (most[y].doubleValue < dark + (bright - dark) * .4) continue;
        if (ink.rows.x < 0) ink.rows.x = y / scale;
        ink.rows.y = y / scale;
    }
    return ink;
}

// What a field shows, in points from its top. AppKit lays a cover over a field
// that reaches above the window, under the title bar. It hides every word on
// macOS 26, so there the picture is of the text view below it.
static Ink inkOfField(void *view, CGFloat top) {
    NSView *pane = (__bridge NSView *)view;
    if (top >= 0) return inkOf(pane);
    AxioTextView *text = textView(view);
    expect(!NSIsEmptyRect(text.visibleRect), "nobody can see the text under the title bar");
    Ink ink = inkOf(text);
    if (ink.rows.x < 0) return ink;
    CGFloat start = [pane convertPoint:NSZeroPoint fromView:text].y;
    ink.rows.x += start;
    ink.rows.y += start;
    return ink;
}

// The words alone, in the font and colour of a field and at its place: drawn
// like the hint, or by a layout manager like typed words.
@interface Words : NSView
@property(nonatomic) AxioTextView *like;
@property(nonatomic) NSString *words;
@property(nonatomic) BOOL laidOut;
@end
@implementation Words
- (BOOL)isFlipped { return YES; }
- (void)drawRect:(NSRect)rect {
    [self.like.backgroundColor setFill];
    NSRectFill(self.bounds);
    NSDictionary *look = @{NSFontAttributeName: self.like.font, NSForegroundColorAttributeName: self.like.textColor};
    NSPoint origin = self.like.textContainerOrigin;
    if (!self.laidOut) {
        [self.words drawAtPoint:NSMakePoint(9, origin.y) withAttributes:look];
        return;
    }
    NSTextStorage *text = [[NSTextStorage alloc] initWithString:self.words attributes:look];
    NSLayoutManager *layout = [NSLayoutManager new];
    NSTextContainer *room = [[NSTextContainer alloc] initWithContainerSize:NSMakeSize(CGFLOAT_MAX, CGFLOAT_MAX)];
    room.lineFragmentPadding = self.like.textContainer.lineFragmentPadding;
    [layout addTextContainer:room];
    [text addLayoutManager:layout];
    [layout drawGlyphsForGlyphRange:[layout glyphRangeForTextContainer:room] atPoint:origin];
}
@end

static Ink inkOfWords(void *view, NSString *words, BOOL laidOut) {
    NSView *pane = (__bridge NSView *)view;
    Words *drawn = [[Words alloc] initWithFrame:pane.frame];
    drawn.like = textView(view);
    drawn.words = words;
    drawn.laidOut = laidOut;
    [pane.superview addSubview:drawn];
    Ink ink = inkOf(drawn);
    [drawn removeFromSuperview];
    return ink;
}

static BOOL sameRows(NSPoint hint, NSPoint typed, CGFloat pixel) {
    return hint.x >= 0 && typed.x >= 0 && fabs(hint.x - typed.x) <= pixel && fabs(hint.y - typed.y) <= pixel;
}

static void printInk(const char *what, Ink ink, BOOL each) {
    fprintf(stderr, "    %s: rows %g to %g, green %.2f to %.2f, picture scale %g\n",
        what, ink.rows.x, ink.rows.y, ink.dark, ink.bright, ink.scale);
    if (!each) return;
    fprintf(stderr, "       ");
    for (NSNumber *row in ink.most) fprintf(stderr, " %.2f", row.doubleValue);
    fprintf(stderr, "\n");
}

static void expectMiddle(void *view, const char *name, const char *when) {
    NSScrollView *pane = (__bridge NSScrollView *)view;
    AxioTextView *text = textView(view);
    CGFloat height = pane.bounds.size.height;
    CGFloat line = [text.layoutManager defaultLineHeightForFont:text.font];
    CGFloat off = lineTop(view) + line / 2 - height / 2;
    // The inset rounds down to whole points, so a line stands up to one point
    // too high and never too low.
    if (off > 0 || off <= -1) {
        fprintf(stderr, "TextViewUndo: %s, %s: the line is %.2f points %s the middle of %g\n",
            name, when, fabs(off), off > 0 ? "below" : "above", height);
        exit(1);
    }
}

// The steps of TextSize in theme.rs.
static const double scales[] = {.85, .9, 1, 1.1, 1.2, 1.3, 1.4, 1.5};

// Only the title of a pull request grows with the text: type_size(42) without
// its border and padding, on whole pixels.
static CGFloat titleHeight(double scale, NSWindow *window) {
    CGFloat pixels = window.backingScaleFactor;
    return round((42 * scale - 12) * pixels) / pixels;
}

// Each kind of short field with the height the app gives it, at every text size.
// A hint that stands elsewhere than typed words is counted, and each one is
// written down, because another version of macOS can draw them differently.
static void checkFields(const char *pass) {
    static const struct { int mode; const char *name; CGFloat top, height; BOOL scaleFirst; } fields[] = {
        {15, "Search settings", 16, 32, NO},
        {8, "Search commands", 82, 32, NO},
        {5, "Chat name", 120, 29, NO},
        {6, "Find", 60, 30, NO},
        {11, "Replace with", 96, 30, YES},
        {25, "Note for the agent", 400, 32, NO},
        {36, "Your own words", 600, 30, NO},
        {32, "Pull request title", 200, 0, YES},
        // A list that scrolls can move a field under the title bar.
        {32, "Pull request title", -10, 0, YES},
    };
    NSWindow *window = appWindow();
    int off = 0;
    for (int i = 0; i < sizeof(fields) / sizeof(fields[0]); i++)
        for (int size = 0; size < sizeof(scales) / sizeof(scales[0]); size++) {
            const char *name = fields[i].name;
            double scale = scales[size];
            CGFloat height = fields[i].height ?: titleHeight(scale, window);
            CGFloat pixel = 1 / window.backingScaleFactor;
            Ink ink[2];
            CGFloat origin[2];
            for (int filled = 0; filled < 2; filled++) {
                void *view = axio_text_create(NULL);
                const char *value = filled ? name : "";
                if (fields[i].scaleFirst) axio_text_scale(view, scale);
                axio_text_set(view, value, strlen(value), fields[i].mode, name, strlen(name), strlen(value), "");
                axio_text_scale(view, scale);
                NSView *box = attach(view, window);
                place(view, box, fields[i].top, NSMakeSize(241, height));
                expectMiddle(view, name, filled ? "filled, first frame" : "empty, first frame");
                expect(textView(view).frame.size.height <= height, "a wheel can move the line of a short field");
                ink[filled] = inkOfField(view, fields[i].top);
                origin[filled] = textView(view).textContainerOrigin.y;
                if (filled && !sameRows(ink[0].rows, ink[1].rows, pixel)) {
                    if (!off) fprintf(stderr, "TextViewUndo: macOS %s, %s\n",
                        NSProcessInfo.processInfo.operatingSystemVersionString.UTF8String, pass);
                    fprintf(stderr, "  %s at %.0f%%: window scale %g, height %g, text from %g empty and %g filled\n",
                        name, scale * 100, window.backingScaleFactor, height, origin[0], origin[1]);
                    printInk("hint", ink[0], !off);
                    printInk("typed", ink[1], !off);
                    if (!off) {
                        printInk("the words with drawAtPoint", inkOfWords(view, @(name), NO), YES);
                        printInk("the words with a layout manager", inkOfWords(view, @(name), YES), YES);
                    }
                    off++;
                }
                axio_text_focus(view);
                expectMiddle(view, name, "with the keyboard");
                place(view, box, fields[i].top, NSMakeSize(180, height));
                expectMiddle(view, name, "in a narrow window");
                axio_text_scale(view, scale == 1 ? 1.5 : 1);
                expectMiddle(view, name, "after another text size");
                axio_text_set(view, "", 0, fields[i].mode, name, strlen(name), 0, "");
                expectMiddle(view, name, "opened again");
                [window makeFirstResponder:nil];
                [box removeFromSuperview];
                axio_text_release(view);
            }
        }
    expect(!off, "the words of an empty field stand elsewhere than typed ones");
}

// Every line of the text is whole at once, and stays there when the run loop
// has ended this event.
static void expectWhole(void *view, double scale, const char *when) {
    CGFloat height = ((__bridge NSView *)view).bounds.size.height;
    CGFloat before = lineTop(view);
    for (int turn = 0; turn < 2; turn++) {
        double line = 0, used = axio_text_height(view, &line);
        CGFloat top = lineTop(view), bottom = top + used;
        if (used != 2 * line || top != before || top < 0 || bottom > height || top > floor((32 - line) / 2)) {
            fprintf(stderr, "TextViewUndo: a title at %.0f%%, %s: %g lines from %g to %g in %g points, turn %d\n",
                scale * 100, when, used / line, top, bottom, height, turn);
            exit(1);
        }
        [(__bridge NSView *)view display];
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0, false);
    }
}

static CGFloat scrolled(void *view) {
    return textView(view).textContainerOrigin.y - lineTop(view);
}

// AppKit's own place of the caret in what shows. At a soft wrap that can be the
// end of one line or the start of the next.
static NSRect caretRect(void *view) {
    AxioTextView *text = textView(view);
    NSRect at = [text firstRectForCharacterRange:NSMakeRange(NSMaxRange(text.selectedRange), 0) actualRange:NULL];
    at = [text convertRect:[text.window convertRectFromScreen:at] fromView:nil];
    NSRect shown = text.enclosingScrollView.documentVisibleRect;
    return NSOffsetRect(at, -NSMinX(shown), -NSMinY(shown));
}

// The line of the caret is whole in the field, and text that fits isn't
// scrolled. AppKit scrolls by whole points, also while somebody types, and the
// height of a title can end on a half.
static void expectCaret(void *view, double scale, const char *when) {
    AxioTextView *text = textView(view);
    NSRect shown = text.enclosingScrollView.documentVisibleRect;
    double line = 0, used = axio_text_height(view, &line);
    CGFloat top = NSMinY(caretRect(view)), bottom = NSMaxY(caretRect(view));
    if (top < 0 || bottom > ceil(NSHeight(shown)) || (used <= NSHeight(shown) && scrolled(view) != 0)) {
        fprintf(stderr, "TextViewUndo: a field at %.0f%%, %s: the caret's line stands from %g to %g in %g points, %g of %g lines scrolled away\n",
            scale * 100, when, top, bottom, NSHeight(shown), scrolled(view) / line, used / line);
        exit(1);
    }
}

// A new text size reaches the text first and the height of its field in the
// next frame. The caret stays in view through both.
static void checkCaret(void) {
    static const struct { int mode; const char *name; CGFloat height; } fields[] = {
        {32, "Pull request title", 0}, {5, "Chat name", 29}, {6, "Find", 30}, {8, "Search commands", 32},
    };
    NSString *texts[] = {
        @"Keep the caret",
        @"Keep the words of every short field in the middle of a Mac window",
        @"Keep the words of every short field in the middle of a Mac window at each text size there is, from the smallest one to the largest one",
    };
    const int sizes = sizeof(scales) / sizeof(scales[0]);
    NSWindow *window = appWindow();
    for (int i = 0; i < sizeof(fields) / sizeof(fields[0]); i++)
        for (int t = 0; t < 3; t++)
            for (int part = 0; part < 3; part++) {
                // Without a line break only the title takes more than one line.
                NSString *shown = fields[i].mode == 32 ? texts[t] :
                    [texts[t] stringByReplacingOccurrencesOfString:@" of " withString:@" of\n"];
                const char *value = shown.UTF8String, *name = fields[i].name;
                void *view = axio_text_create(NULL);
                axio_text_scale(view, scales[0]);
                axio_text_set(view, value, strlen(value), fields[i].mode, name, strlen(name), texts[t].length * part / 2, "");
                NSView *box = attach(view, window);
                NSRange caret = textView(view).selectedRange;
                // Up through every size, down again, then from each end to the other.
                for (int step = 0; step < 2 * sizes + 2; step++) {
                    int size = step < sizes ? step : step < 2 * sizes ? 2 * sizes - 1 - step : step == 2 * sizes ? sizes - 1 : 0;
                    double scale = scales[size];
                    char when[120];
                    snprintf(when, sizeof(when), "%s, text %d, caret %d of 2, step %d", name, t + 1, part, step);
                    axio_text_scale(view, scale);
                    CGFloat height = fields[i].height ?: titleHeight(scale, window);
                    place(view, box, 200, NSMakeSize(366, height));
                    expectCaret(view, scale, when);
                    place(view, box, 200, NSMakeSize(241, height));
                    expectCaret(view, scale, when);
                    place(view, box, 200, NSMakeSize(366, height));
                    expectCaret(view, scale, when);
                }
                expect(NSEqualRanges(textView(view).selectedRange, caret), "a new size moved the caret");
                NSSize narrow = NSMakeSize(200, ((__bridge NSView *)view).frame.size.height);
                place(view, box, 200, narrow);
                CGFloat away = part ? 0 : 10;
                [textView(view) scrollPoint:NSMakePoint(0, away)];
                expect(t < 2 || scrolled(view) == away, "a wheel can't move text that doesn't fit");
                place(view, box, 200, narrow);
                expect(t < 2 || scrolled(view) == away, "a field of the same size went back to its caret");
                [box removeFromSuperview];
                axio_text_release(view);
            }
}

// The caret stands inside a field that keeps one line, in the middle and
// without scroll bars. Text that fits, and the start of a longer one, show the
// space before the first letter too.
static void expectOneLine(void *view, const char *name, double scale, const char *when) {
    NSScrollView *pane = (__bridge NSScrollView *)view;
    AxioTextView *text = textView(view);
    NSLayoutManager *layout = text.layoutManager;
    NSRect shown = pane.documentVisibleRect;
    double line = 0, used = axio_text_height(view, &line);
    NSUInteger at = NSMaxRange(text.selectedRange);
    CGFloat end = NSMaxX([layout usedRectForTextContainer:text.textContainer]);
    CGFloat x = NSMinX(caretRect(view));
    const char *wrong = used != line ? "wraps" :
        x < 0 || x + 1 > NSWidth(shown) ? "hides its caret" :
        NSMinX(shown) > 0 && (at == 0 || end + 2 * text.textContainerOrigin.x <= NSWidth(shown)) ? "hides its start" :
        pane.hasVerticalScroller || pane.hasHorizontalScroller ? "has a scroll bar" :
        ceil(NSMaxX(text.frame)) < NSMaxX(shown) || text.frame.origin.x != 0 ? "leaves room that takes no click" : NULL;
    if (wrong) {
        fprintf(stderr, "TextViewUndo: %s at %.0f%%, %s: the field %s (%g lines, caret at %g, scrolled %g, text %g of %g points)\n",
            name, scale * 100, when, wrong, used / line, x, NSMinX(shown), NSWidth(text.frame), NSWidth(shown));
        exit(1);
    }
    expectMiddle(view, name, when);
}

// The caret at a soft wrap belongs to the line that AppKit draws it in.
static void checkWrapEnds(void) {
    NSWindow *window = appWindow();
    void *view = axio_text_create(NULL);
    AxioTextView *text = textView(view);
    NSView *box = attach(view, window);
    const char *value = "Keep the words of every short field in the middle of a Mac window";
    axio_text_set(view, value, strlen(value), 32, "Pull request title", 18, 0, "");
    place(view, box, 200, NSMakeSize(241, 60));
    NSRange line;
    [text.layoutManager lineFragmentRectForGlyphAtIndex:0 effectiveRange:&line];
    [text setSelectedRange:NSMakeRange(line.length, 0) affinity:NSSelectionAffinityDownstream stillSelecting:NO];
    CGFloat next = NSMinY(caretRect(view));
    [text setSelectedRange:NSMakeRange(line.length, 0) affinity:NSSelectionAffinityUpstream stillSelecting:NO];
    expect(NSMinY(caretRect(view)) < next, "a caret at the end of a line is looked for in the next one");
    [box removeFromSuperview];
    axio_text_release(view);
}

static void turn(void) { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0, false); }

// A new field opens at the end of a text that is a little longer than it, or a
// lot. The caret is inside from the first frame on.
static void checkOpensAtEnd(void) {
    static const struct { int mode; const char *name; CGFloat height; } fields[] = {
        {5, "Chat name", 29}, {6, "Find", 30}, {8, "Search commands", 32},
    };
    NSString *all = @"Signal background reviews and replies from every chat in this window and in the others";
    NSWindow *window = appWindow();
    for (int i = 0; i < sizeof(fields) / sizeof(fields[0]); i++)
        for (int size = 0; size < sizeof(scales) / sizeof(scales[0]); size++)
            for (NSUInteger length = 1; length <= all.length; length++) {
                const char *value = [all substringToIndex:length].UTF8String;
                void *view = axio_text_create(NULL);
                NSView *box = attach(view, window);
                axio_text_scale(view, scales[size]);
                axio_text_set(view, value, strlen(value), fields[i].mode, fields[i].name, strlen(fields[i].name), length, "");
                place(view, box, 60, NSMakeSize(241, fields[i].height));
                expectOneLine(view, fields[i].name, scales[size], "opened at the end");
                axio_text_set(view, "", 0, fields[i].mode, fields[i].name, strlen(fields[i].name), 0, "");
                axio_text_set(view, value, strlen(value), fields[i].mode, fields[i].name, strlen(fields[i].name), length, "");
                expectOneLine(view, fields[i].name, scales[size], "filled again");
                for (int other = 0; other < sizeof(scales) / sizeof(scales[0]); other++) {
                    axio_text_scale(view, scales[other]);
                    expectOneLine(view, fields[i].name, scales[other], "at the end in another text size");
                }
                axio_text_scale(view, scales[size]);
                [textView(view) insertText:@"i" replacementRange:NSMakeRange(NSNotFound, 0)];
                expectOneLine(view, fields[i].name, scales[size], "one more letter at the end");
                [textView(view) deleteBackward:nil];
                expectOneLine(view, fields[i].name, scales[size], "one letter fewer at the end");
                [box removeFromSuperview];
                axio_text_release(view);
            }
}

// Text that is longer than its field moves sideways under the caret.
static void checkOneLine(void) {
    static const struct { int mode; const char *name; CGFloat height; } fields[] = {
        {15, "Search settings", 32}, {5, "Chat name", 29}, {6, "Find", 30}, {8, "Search commands", 32},
    };
    NSString *start = @"Signal background reviews and replies", *rest = @" from every chat in this window and in the others";
    NSString *all = [start stringByAppendingString:rest], *word = @"ほげほげほげほげほげほげ";
    const char *whole = all.UTF8String;
    NSWindow *window = appWindow();
    [(TestApplication *)NSApp setTestWindow:window];
    for (int i = 0; i < sizeof(fields) / sizeof(fields[0]); i++)
        for (int size = 0; size < sizeof(scales) / sizeof(scales[0]); size++) {
            const char *name = fields[i].name;
            const int mode = fields[i].mode;
            const double scale = scales[size];
            const NSSize wide = NSMakeSize(241, fields[i].height);
            void *view = axio_text_create(NULL);
            AxioTextView *text = textView(view);
            NSView *box = attach(view, window);
            axio_text_scale(view, scale);
            for (int part = 0; part < 3; part++) {
                axio_text_set(view, whole, strlen(whole), mode, name, strlen(name), all.length * part / 2, "");
                place(view, box, 60, wide);
                expectOneLine(view, name, scale, "first frame");
                axio_text_focus(view);
                expectOneLine(view, name, scale, "with the keyboard");
                place(view, box, 60, NSMakeSize(130, wide.height));
                expectOneLine(view, name, scale, "in a narrow window");
                place(view, box, 60, NSMakeSize(470, wide.height));
                expectOneLine(view, name, scale, "in a wide window");
                place(view, box, 60, wide);
                expectOneLine(view, name, scale, "in the same window again");
                for (int other = 0; other < sizeof(scales) / sizeof(scales[0]); other++) {
                    axio_text_scale(view, scales[other]);
                    expectOneLine(view, name, scales[other], "in another text size");
                }
                axio_text_scale(view, scale);
                expectOneLine(view, name, scale, "in its text size again");
            }

            [text moveToBeginningOfLine:nil];
            expectOneLine(view, name, scale, "at Home");
            for (int step = 0; step < 14; step++) {
                [text moveWordRight:nil];
                expectOneLine(view, name, scale, "word by word");
            }
            for (int step = 0; step < 90; step++) {
                [text moveLeft:nil];
                expectOneLine(view, name, scale, "letter by letter");
            }
            [text moveToEndOfLine:nil];
            expectOneLine(view, name, scale, "at End");
            for (int step = 0; step < 15; step++) [text moveWordLeftAndModifySelection:nil];
            CGFloat first = text.textContainerOrigin.x + text.textContainer.lineFragmentPadding;
            expect(text.selectedRange.length == all.length && NSMinX(text.enclosingScrollView.documentVisibleRect) <= first,
                   "a selection by word doesn't show where it goes");
            // The mouse holds a selection beyond the right edge.
            NSPoint beyond = [text.enclosingScrollView convertPoint:NSMakePoint(300, 15) toView:nil];
            NSEvent *drag = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDragged location:beyond modifierFlags:0
                timestamp:0 windowNumber:window.windowNumber context:nil eventNumber:0 clickCount:1 pressure:1];
            for (int step = 0; step < 40; step++) [text autoscroll:drag];
            expect(NSMaxX(text.enclosingScrollView.documentVisibleRect) == NSMaxX(text.frame), "a drag stops at the edge");
            [text selectAll:nil];
            [text insertText:@"" replacementRange:NSMakeRange(NSNotFound, 0)];
            expectOneLine(view, name, scale, "emptied");

            axio_text_set(view, start.UTF8String, strlen(start.UTF8String), mode, name, strlen(name), start.length, "");
            [text insertText:rest replacementRange:NSMakeRange(NSNotFound, 0)];
            turn();
            expectOneLine(view, name, scale, "typed");
            undo(view);
            expect(shows(view, start), "the letters did not go");
            expectOneLine(view, name, scale, "after undo");
            redo(view);
            expect(shows(view, all), "the letters did not come back");
            expectOneLine(view, name, scale, "after redo");
            [text setMarkedText:word selectedRange:NSMakeRange(word.length, 0) replacementRange:NSMakeRange(NSNotFound, 0)];
            expectOneLine(view, name, scale, "while a word is composed at the edge");
            expect(NSEqualRanges(text.markedRange, NSMakeRange(all.length, word.length)), "the composed word was disturbed");
            [text insertText:word replacementRange:NSMakeRange(NSNotFound, 0)];
            expectOneLine(view, name, scale, "with the composed word");

            // The same view shows a text that wraps, and the other way round.
            static const struct { int mode; const char *name; } wraps[] = {{32, "Pull request title"}, {33, "Pull request text"}};
            for (int to = 0; to < 2; to++) {
                axio_text_set(view, whole, strlen(whole), wraps[to].mode, wraps[to].name, strlen(wraps[to].name), all.length, "");
                double line = 0;
                expect(axio_text_height(view, &line) > line, "a text of several lines keeps one");
                expect(NSMinX(text.enclosingScrollView.documentVisibleRect) == 0 && NSWidth(text.frame) == 241 &&
                       text.enclosingScrollView.hasVerticalScroller && !text.enclosingScrollView.hasHorizontalScroller,
                       "a field of one line left something behind");
                expectCaret(view, scale, "after a field of one line");
                axio_text_set(view, whole, strlen(whole), mode, name, strlen(name), all.length, "");
                expectOneLine(view, name, scale, "after a text that wraps");
                axio_text_set(view, "a", 1, mode, name, strlen(name), 1, "");
                expectOneLine(view, name, scale, "after a longer text");
                axio_text_set(view, whole, strlen(whole), mode, name, strlen(name), all.length, "");
            }
            [window makeFirstResponder:nil];
            [box removeFromSuperview];
            axio_text_release(view);
        }
}

// A title that wraps shows both lines where two fit, however it came to wrap.
static void checkWraps(void) {
    NSString *first = @"Keep the words of every short field", *rest = @" in the middle of a Mac";
    const char *whole = [first stringByAppendingString:rest].UTF8String, *name = "Pull request title";
    NSWindow *window = appWindow();
    [(TestApplication *)NSApp setTestWindow:window];
    for (int size = 3; size < sizeof(scales) / sizeof(scales[0]); size++) {
        double scale = scales[size];
        NSSize wide = NSMakeSize(366, titleHeight(scale, window));
        void *view = axio_text_create(NULL);
        AxioTextView *text = textView(view);
        NSView *box = attach(view, window);
        axio_text_scale(view, scale);
        axio_text_set(view, whole, strlen(whole), 32, name, strlen(name), strlen(whole), "");
        place(view, box, 200, wide);
        expectWhole(view, scale, "first frame");
        axio_text_focus(view);
        expectWhole(view, scale, "with the keyboard");
        place(view, box, 200, NSMakeSize(720, wide.height));
        expectMiddle(view, name, "on one line in a wide window");
        text.selectedRange = NSMakeRange(5, 9);
        place(view, box, 200, wide);
        expectWhole(view, scale, "in a narrow window again");
        axio_text_scale(view, .85);
        place(view, box, 200, NSMakeSize(366, titleHeight(.85, window)));
        expectMiddle(view, name, "on one line in small text");
        axio_text_scale(view, scale);
        place(view, box, 200, wide);
        expectWhole(view, scale, "in large text again");
        expect(NSEqualRanges(text.selectedRange, NSMakeRange(5, 9)) && !text.undoManager.canUndo,
               "placing the lines changed the selection or undo");

        axio_text_set(view, first.UTF8String, strlen(first.UTF8String), 32, name, strlen(name), first.length, "");
        expectMiddle(view, name, "before typing");
        [text insertText:rest replacementRange:NSMakeRange(NSNotFound, 0)];
        expectWhole(view, scale, "typed");
        undo(view);
        expect(shows(view, first), "placing the lines took a step of undo");
        expectMiddle(view, name, "after undo");
        redo(view);
        expectWhole(view, scale, "after redo");
        expect(text.selectedRange.location == text.string.length, "placing the lines moved the caret");
        CGFloat top = lineTop(view);
        [text insertText:@" window at each text size there is, from the smallest one to the largest" replacementRange:NSMakeRange(NSNotFound, 0)];
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0, false);
        double line = 0;
        expect(axio_text_height(view, &line) >= 3 * line, "the text takes no third line");
        expectCaret(view, scale, "in a third line");
        undo(view);
        expectWhole(view, scale, "after a third line");
        expect(lineTop(view) == top, "two lines came back to another place");
        undo(view);

        text.selectedRange = NSMakeRange(first.length, 0);
        NSString *word = @"ほげほげほげほげほげほげほげほげ";
        [text setMarkedText:word selectedRange:NSMakeRange(3, 2) replacementRange:NSMakeRange(NSNotFound, 0)];
        expectWhole(view, scale, "while a word is composed");
        expect(NSEqualRanges(text.markedRange, NSMakeRange(first.length, word.length)) &&
               NSEqualRanges(text.selectedRange, NSMakeRange(first.length + 3, 2)), "placing the lines disturbed a composed word");
        [text setMarkedText:@"" selectedRange:NSMakeRange(0, 0) replacementRange:NSMakeRange(NSNotFound, 0)];
        expect(shows(view, first), "the composed word did not go");
        expectMiddle(view, name, "after a composed word was given up");
        [window makeFirstResponder:nil];
        [box removeFromSuperview];
        axio_text_release(view);
    }
}

// Text of several lines keeps its inset and stays where somebody scrolled it.
static void checkScroll(void) {
    static const struct { int mode; const char *name; } kinds[] = {
        {3, "Agent prompt"}, {33, "Pull request text"}, {0, "Draft"}, {1, "File editor"}, {2, "Review edits"},
    };
    NSMutableString *lines = [NSMutableString string];
    for (int i = 0; i < 60; i++) [lines appendFormat:@"line %d\n", i];
    const char *value = lines.UTF8String;
    NSWindow *window = appWindow();
    for (int i = 0; i < sizeof(kinds) / sizeof(kinds[0]); i++) {
        const char *name = kinds[i].name;
        void *view = axio_text_create(NULL);
        AxioTextView *text = textView(view);
        axio_text_set(view, value, strlen(value), kinds[i].mode, name, strlen(name), 0, "");
        NSView *box = attach(view, window);
        place(view, box, 60, NSMakeSize(400, 170));
        [text.layoutManager ensureLayoutForTextContainer:text.textContainer];
        [text sizeToFit];
        expect(lineTop(view) == 12, "the first of several lines moved");
        [text scrollPoint:NSMakePoint(0, 200)];
        expect(scrolled(view) == 200, "a field of several lines did not scroll");
        place(view, box, 60, NSMakeSize(400, 120));
        expect(scrolled(view) == 200, "a lower field of several lines lost its place");
        place(view, box, 60, NSMakeSize(400, 170));
        expect(scrolled(view) == 200, "a higher field of several lines lost its place");
        place(view, box, -10, NSMakeSize(400, 170));
        expect(scrolled(view) == 200, "the title bar moved a field of several lines");
        [box removeFromSuperview];
        axio_text_release(view);
    }
}

static void checkShortFields(const char *pass) {
    checkFields(pass);
    checkWrapEnds();
    checkCaret();
    checkOpensAtEnd();
    checkOneLine();
    checkWraps();
    checkScroll();
}

static CGFloat onePixel(id window, SEL name) { return 1; }

int main(void) {
    @autoreleasepool {
        [TestApplication sharedApplication];
        checkNames();
        checkShortFields("at the scale of the display");
        // Again as on a display that isn't Retina, where AppKit has no half points.
        Method scale = class_getInstanceMethod(NSWindow.class, @selector(backingScaleFactor));
        IMP own = method_setImplementation(scale, (IMP)onePixel);
        checkShortFields("with one pixel to a point");
        method_setImplementation(scale, own);
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 600, 400)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        [(TestApplication *)NSApp setTestWindow:window];
        expect(NSApp.keyWindow == window, "test window cannot receive key commands");
        void *chat = axio_text_create(NULL);
        void *file = axio_text_create(NULL);
        void *field = axio_text_create(NULL);
        [window.contentView addSubview:(__bridge NSView *)chat];
        [window.contentView addSubview:(__bridge NSView *)file];
        [window.contentView addSubview:(__bridge NSView *)field];
        {
            load(chat, "before 🪸", 3, "drop");
            AxioTextView *prompt=textView(chat);
            [prompt selectAll:nil];
            NSArray *urls=@[@"file:///project/sea%20salt.rs", @"file:///project/foo"];
            uint64_t revision=prompt.revision;
            expect([prompt.acceptableDragTypes containsObject:NSPasteboardTypeFileURL], "file drags must reach the prompt");
            expect(!trialFileDrop(prompt, urls, NSDragOperationMove), "never move a dropped file");
            expect(trialFileDrop(prompt, urls, NSDragOperationCopy), "queue file names");
            expect([prompt.string isEqualToString:@"before 🪸"] && prompt.revision==revision &&
                prompt.selectedRange.length==prompt.string.length && !prompt.undoManager.canUndo,
                "AppKit inserted a raw path or changed the selection");
            size_t bytes=axio_take_drop(chat,NULL,0);
            expect(bytes>0 && bytes<1024, "missing drop");
            char buffer[1024];
            expect(axio_take_drop(chat,buffer,sizeof(buffer))==bytes && !axio_take_drop(chat,NULL,0), "take only once");
            NSArray *names=[NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:buffer length:bytes] options:0 error:NULL];
            expect([names isEqual:@[@"/project/sea salt.rs",@"/project/foo"]], "incorrect path list");
            expect(!trialFileDrop(prompt, @[urls[0],@"file://elsewhere/share/file"], NSDragOperationCopy),
                "remote URL should refuse both names");
            expect(axio_take_drop(chat,buffer,sizeof(buffer))==2 && !memcmp(buffer,"[]",2), "partial path list");
            [prompt setMarkedText:@"文" selectedRange:NSMakeRange(1,0) replacementRange:NSMakeRange(0,0)];
            expect(!trialFileDrop(prompt, urls, NSDragOperationCopy), "drop during text composition");
            [prompt unmarkText];
            prompt.selectedRange=NSMakeRange(0,0);
            expect(trialFileDrop(prompt, urls, NSDragOperationCopy), "queue again");
            prompt.selectedRange=NSMakeRange(1,0);
            expect(!axio_take_drop(chat,NULL,0), "caret change kept the drop");
            expect(trialFileDrop(prompt, urls, NSDragOperationCopy), "queue before switching");
            load(chat, "new chat", 3, "elsewhere");
            expect(!axio_take_drop(chat,NULL,0), "buffer switch kept the drop");
            load(chat, "draft", 0, "note");
            expect(!trialFileDrop(prompt, urls, NSDragOperationCopy), "not a project composer");
        }
        load(file, "prefix", 1, "surrogate.rs");
        const unichar units[]={0xd83d,0xde00,0xd83d,'x',0xdc00};
        enterText(file,[NSString stringWithCharacters:units length:5]);
        size_t count=0;
        const char *encoded=axio_text_get(file,&count);
        expect(encoded && count==strlen("prefix😀�x�") && !memcmp(encoded,"prefix😀�x�",count),
            "capture preserves valid pairs and replaces isolated surrogates");
        textView(file).selectedRange=NSMakeRange(9,1);
        size_t from=0,to=0;
        expect(axio_selection(file,&from,&to) && from==strlen("prefix😀�") && to==from+1,
            "selection uses the same repaired UTF-8 offsets as capture");
        load(file, "🪸 let a", 1, "highlight.rs");
        textView(file).selectedRange=NSMakeRange(3,3);
        AxioColorRun token={3,3,1};
        axio_highlight(file,&token,1);
        axio_wrap(file,false);
        expect(textView(file).horizontallyResizable &&
            [textView(file).layoutManager temporaryAttribute:NSForegroundColorAttributeName atCharacterIndex:3 effectiveRange:NULL] != nil, "source colour and horizontal scrolling");
        axio_wrap(file,true);
        expect(!textView(file).horizontallyResizable && NSEqualRanges(textView(file).selectedRange,NSMakeRange(3,3)) && !textView(file).undoManager.canUndo, "display preferences preserve selection and undo");
        NSString *source=[@"word " stringByPaddingToLength:180 withString:@"word " startingAtIndex:0];
        load(file,source.UTF8String,1,"wrap.rs");
        double sourceLine=0;
        double narrow=axio_text_height(file,&sourceLine);
        axio_wrap(file,false);
        expect(axio_text_height(file,&sourceLine)<narrow, "unwrapped source still breaks across rows");
        axio_wrap(file,true);
        expect(axio_text_height(file,&sourceLine)==narrow, "wrapping did not restore the original source width");
        load(file, "🪸 é", 1, "selection");
        textView(file).selectedRange=NSMakeRange(0,3);
        size_t start=0, end=0;
        expect(axio_location(file,&start,&end) && start==0 && end==3, "capture the exact file range");
        expect(axio_restore_location(file,5,5), "go to end of file");
        expect(!axio_restore_location(file,1,3) && !axio_restore_location(file,4,5) &&
               !axio_restore_location(file,3,6) && !axio_restore_location(file,3,0) &&
               axio_cursor(file)==5, "reject split characters and stale offsets without moving");
        expect(axio_restore_location(file,start,end), "return to a selected range");
        load(file, "next", 1, "another");
        load(file, "🪸 é", 1, "selection");
        expect(NSEqualRanges(textView(file).selectedRange, NSMakeRange(0,3)),
               "returning to an unchanged tab should restore the selection");
        load(file, "next", 1, "another");
        load(file, "changed", 1, "selection");
        expect(textView(file).selectedRange.length==0, "a selection cannot follow replaced text");
        load(chat, "", 3, "chat one");
        expect(!axio_location(chat,&start,&end) && !axio_restore_location(chat,0,0),
               "file navigation cannot target the composer");
        load(file, "source", 1, "file a");
        load(field, "", 14, "");
        expect(textView(field).field && [textView(field).accessibilityLabel isEqual:@"New file path"],
               "the file path has its own accessible field");
        load(field, "", 20, "");
        expect(textView(field).field && [textView(field).accessibilityLabel isEqual:@"New folder path"],
               "the folder path has its own accessible field");
        load(field, "src/a.rs", 21, "");
        expect(textView(field).field && [textView(field).accessibilityLabel isEqual:@"New path for this file"],
               "moving a file has its own accessible field");
        load(file, "stale", 1, "moved.rs");
        enterText(file, @"!");
        load(file, "", 1, "before.rs");
        enterText(file, @"kept");
        axio_text_rename(file, "before.rs", "moved.rs");
        load(file, "source", 1, "file a");
        load(file, "kept", 1, "moved.rs");
        undo(file);
        expect(shows(file,@""), "a moved file must keep its undo history");
        redo(file);
        load(file, "source", 1, "file a");
        load(file, "kept", 1, "before.rs");
        undo(file);
        expect(shows(file,@"kept"), "a new file at the old path must not inherit undo");
        load(file, "source", 1, "file a");
        load(field, "", 15, "");
        expect(textView(field).field && [textView(field).accessibilityLabel isEqual:@"Search settings"],
               "settings is distinct from the command palette");
        load(field, "wave.txt:2", 16, "");
        expect(textView(field).field && [textView(field).accessibilityLabel isEqual:@"Search changed lines"],
               "changed line search must have a distinct accessible field");
        load(field, "3:2", 17, "");
        expect(textView(field).field && [textView(field).accessibilityLabel isEqual:@"Line and optional column"],
               "go to line must identify the optional column");
        load(field, "", 32, "");
        expect(textView(field).field && [textView(field).accessibilityLabel isEqual:@"Pull request title"],
               "the title of a pull request has its own accessible field");
        load(field, "", 34, "");
        expect(textView(field).field && [textView(field).accessibilityLabel isEqual:@"What new worktrees get"],
               "the choices for new worktrees must not share the field of another list");
        load(field, "", 35, "");
        expect(textView(field).field && [textView(field).accessibilityLabel isEqual:@"Search choices for this set-up"],
               "the steps of a set-up must not share the text of a pull request");
        load(field, "", 4, "");

        load(chat, "", 3, "recover");
        uint64_t revision=axio_revision(chat);
        axio_text_focus(chat);
        axio_text_focus(file);
        expect(axio_recover(chat,revision,"🍃",strlen("🍃")), "save panel focus changes must not lose a valid restore");
        expect(shows(chat,@"🍃") && !textView(chat).undoManager.groupingLevel, "recovery is a complete edit");
        expect(!axio_recover(chat,axio_revision(chat),"x",1), "never overwrite a prompt");
        undo(chat);
        expect(shows(chat,@""), "single undo removes restored draft");
        expect(!axio_recover(chat,revision,"x",1), "edit and undo must invalidate late recovery");
        revision=axio_revision(chat);
        load(chat, "", 3, "different");
        expect(!axio_recover(chat,revision,"x",1), "same text in different chat");
        load(file,"old",1,"source");
        expect(axio_recover(file,axio_revision(file),"new",3), "recover a clean file");
        undo(file);
        expect(shows(file,@"old"), "file recovery must undo in one step");
        load(file,"A\n🪸\nz",1,"merge.txt");
        expect(axio_combine(file,"A\n🪸\nZ","a\n🪸\nz","a\n🪸\nZ",6,6), "combine separate edits");
        expect(!textView(file).undoManager.groupingLevel, "combine must end its undo group");
        axio_text_focus(file);
        [textView(file) replaceRange:textView(file).selectedRange withDraft:@"!"];
        undo(file);
        expect(shows(file,@"A\n🪸\nZ") && !axio_take_base(file), "ordinary undo changed the base");
        load(file,"other",1,"other.txt");
        load(file,"A\n🪸\nZ",1,"merge.txt");
        undo(file);
        const char *base=axio_take_base(file);
        expect(shows(file,@"A\n🪸\nz") && base && !strcmp(base,"a\n🪸\nz"), "undo must restore the old disk base");
        expect(!axio_take_base(file), "same transition delivered twice");
        redo(file);
        base=axio_take_base(file);
        expect(shows(file,@"A\n🪸\nZ") && base && !strcmp(base,"a\n🪸\nZ"), "redo must restore the combined base");
        undo(file);
        enterText(file,@"?");
        base=axio_take_base(file);
        expect(base && !strcmp(base,"a\n🪸\nz"), "typing after undo lost the old disk base");
        load(file,"A\nb\nc",1,"saved.txt");
        expect(axio_combine(file,"A\nb\nC","a\nb\nc","a\nb\nC",5,5), "combine before saving");
        [textView(file) replaceRange:textView(file).selectedRange withDraft:@"!"];
        axio_mark_saved(file);
        undo(file);
        undo(file);
        base=axio_take_base(file);
        expect(base && !strcmp(base,"a\nb\nc"), "undo after a save lost the previous base");
        redo(file);
        base=axio_take_base(file);
        expect(base && !strcmp(base,"A\nb\nC!") && shows(file,@"A\nb\nC"), "redo lost the last saved base");
        load(file,"review",2,"");
        expect(!axio_recover(file,axio_revision(file),"x",1), "review is read only");
        load(file, "source", 1, "file a");

        load(chat, "", 3, "recall");
        const char *prompts="[\"Earlier ☃\",\"Latest α\"]";
        axio_prompt_history(chat,prompts,strlen(prompts));
        axio_text_focus(chat);
        [textView(chat) moveUp:nil];
        expect(shows(chat, @"Latest α"), "up in empty prompt recalls latest");
        [textView(chat) moveUp:nil];
        expect(shows(chat, @"Earlier ☃"), "up moves to earlier prompt");
        [textView(chat) moveDown:nil];
        expect(shows(chat, @"Latest α"), "down returns to newer prompt");
        [textView(chat) moveDown:nil];
        expect(shows(chat, @""), "down at newest restores empty draft");
        undo(chat);
        expect(shows(chat, @"Latest α"), "recall is undoable in one step");
        [textView(chat) setSelectedRange:NSMakeRange(textView(chat).string.length,0)];
        enterText(chat, @"!");
        [textView(chat) moveUp:nil];
        expect(shows(chat, @"Latest α!"), "history overwrote an edited draft");
        load(chat,"",3,"different chat");
        [textView(chat) moveUp:nil];
        expect(shows(chat,@""), "recall crossed chats");
        load(chat, "", 3, "chat one");

        // Each draft keeps its own history while another one is shown.
        enterText(chat, @"abc");
        expect(textView(chat).undoManager.canUndo, "typing should be undoable");
        load(chat, "second draft", 3, "chat two");
        undo(chat);
        expect(shows(chat, @"second draft"), "undo crossed chats");
        enterText(chat, @"!");
        load(chat, "abc", 3, "chat one");
        undo(chat);
        expect(shows(chat, @""), "a draft lost its undo while another chat was shown");
        redo(chat);
        expect(shows(chat, @"abc"), "a draft lost its redo while another chat was shown");
        load(chat, "second draft!", 3, "chat two");
        undo(chat);
        expect(shows(chat, @"second draft"), "the second draft lost its own undo");
        redo(chat);

        // Review replaces the editor text. Returning must restore the history.
        enterText(file, @" edited");
        load(file, "+ source edited\n", 2, "");
        undo(file);
        expect(shows(file, @"+ source edited\n"), "undo changed the read-only review");
        load(file, "source edited", 1, "file a");
        undo(file);
        expect(shows(file, @"source"), "undo was lost after reviewing edits");
        redo(file);
        expect(shows(file, @"source edited"), "redo was lost after reviewing edits");

        // Files keep separate histories, and only the focused editor changes.
        load(file, "another file", 1, "file b");
        undo(file);
        expect(shows(file, @"another file"), "undo crossed files");
        enterText(file, @"!");
        load(file, "source edited", 1, "file a");
        undo(chat);
        expect(shows(chat, @"second draft"), "chat lost its own undo");
        expect(shows(file, @"source edited"), "chat undo changed the file");
        undo(file);
        expect(shows(file, @"source"), "a file lost its undo while another file was shown");
        expect(shows(chat, @"second draft"), "file undo changed the draft");
        redo(file);
        expect(shows(file, @"source edited"), "file redo missed its editor");
        expect(shows(chat, @"second draft"), "file redo changed the draft");
        load(file, "another file!", 1, "file b");
        undo(file);
        expect(shows(file, @"another file"), "the second file lost its own undo");
        redo(file);

        // History describes edits to one text. It cannot apply to another.
        load(file, "source edited", 1, "file a");
        load(file, "another file!", 1, "file b");
        load(file, "changed on disk", 1, "file a");
        undo(file);
        expect(shows(file, @"changed on disk"), "undo applied to text it was not recorded for");
        load(file, "another file!", 1, "file b");
        expect(textView(file).undoManager.canUndo, "the second file lost its history");
        axio_text_forget(file, "file b");
        undo(file);
        expect(shows(file, @"another file!"), "undo survived a reload from disk");

        // Fields without a key never inherit history.
        enterText(field, @"search");
        load(field, "rename", 5, "");
        undo(field);
        expect(shows(field, @"rename"), "search undo reached rename");

        load(field, "tide", 6, "");
        axio_focus_query(field);
        expect(NSApp.keyWindow.firstResponder==textView(field) &&
            NSEqualRanges(textView(field).selectedRange, NSMakeRange(0,4)),
            "reopening Find must select the previous query");
        enterText(field, @"reef");
        expect(shows(field, @"reef"), "reopening Find appended the next query");

        [(__bridge NSView *)field removeFromSuperview];
        axio_focus_query(field);
        expect(NSEqualRanges(textView(field).selectedRange,NSMakeRange(0,4)),
            "a Find field awaiting attachment must also select the query");
        [window.contentView addSubview:(__bridge NSView *)field];

        load(chat, "", 3, "reuse");
        enterText(chat, @"unsent");
        undo(chat);
        const char *prompt="an earlier prompt";
        expect(axio_draft_insert(chat, axio_draft_stamp(chat), prompt, strlen(prompt)), "reuse failed");
        expect(!textView(chat).undoManager.groupingLevel, "insertion left a group open");
        undo(chat);
        expect(shows(chat, @""), "undo failed to remove the reused prompt");
        redo(chat);
        expect(shows(chat, @"an earlier prompt"), "redo failed to restore the reused prompt");

        textView(chat).selectedRange=NSMakeRange(0,2);
        expect(axio_append_context(chat,"\nexcerpt",8),"append selection to prompt");
        expect(shows(chat,@"an earlier prompt\nexcerpt"),"context replaced draft text");
        undo(chat);
        expect(shows(chat,@"an earlier prompt"),"context must undo independently");
        const char *patch="\n\nwave.txt · Staged patch (snapshot)\n```diff\n@@ -1,1 +1,1 @@\n-x\n+🌊\n```\n";
        expect(axio_append_context(chat,patch,strlen(patch)), "append a reviewed patch");
        expect(shows(chat, [@"an earlier prompt" stringByAppendingString:@(patch)]) &&
               !textView(chat).undoManager.groupingLevel,"patch insertion must end its own edit");
        undo(chat);
        expect(shows(chat,@"an earlier prompt"),"one undo removes only the patch");
        uint64_t beforeZoom=axio_revision(chat);
        textView(chat).selectedRange=NSMakeRange(3,7);
        axio_text_scale(chat,1.5);
        expect(fabs(textView(chat).font.pointSize-22.5)<0.01 &&
            NSEqualRanges(textView(chat).selectedRange,NSMakeRange(3,7)) &&
            axio_revision(chat)==beforeZoom,"resizing a draft must not edit or lose selection");
        redo(chat);
        expect(shows(chat, [@"an earlier prompt" stringByAppendingString:@(patch)]),
            "text size must not invalidate redo");
        axio_text_scale(chat,1);
        load(file,"start\nend",1,"sized");
        axio_text_scale(file,1.5);
        expect(textView(file).font.pointSize==21 && textView(file).enclosingScrollView.verticalRulerView.ruleThickness>=54,
            "the editor and gutter must both scale");
        load(file,"+ changed",2,"");
        expect(textView(file).font.pointSize==21,"a new review must keep the selected size");
        axio_text_scale(file,0.85);
        expect(fabs(textView(file).font.pointSize-11.9)<0.01,"smaller review text");
        axio_text_scale(file,1);
        load(chat, "one", 3, "measure");
        double line=0;
        double first=axio_text_height(chat, &line);
        expect(line>0 && first>=line, "missing line height");
        load(chat, "one\n", 3, "measure");
        expect(axio_text_height(chat, &line)>first, "trailing newline did not grow");
        NSString *wide=[@"word " stringByPaddingToLength:100 withString:@"word " startingAtIndex:0];
        load(chat, wide.UTF8String, 3, "measure");
        double wrapped=axio_text_height(chat, &line);
        expect(wrapped>first, "soft wraps did not grow");
        [(__bridge NSScrollView *)chat setFrameSize:NSMakeSize(225, 60)];
        expect(axio_text_height(chat, &line)>wrapped, "narrowing the editor did not reflow");
        load(chat, "", 3, "measure");
        expect(axio_text_height(chat, &line)==first, "empty draft did not shrink");

        load(chat, "local", 0, "scratchpad");
        axio_text_focus(chat);
        expect(axio_draft_insert(chat, axio_draft_stamp(chat), " words", 6) &&
            shows(chat, @"local words"), "the scratchpad refused dictated words");
        load(chat, "local", 1, "source file");
        axio_text_focus(chat);
        expect(!axio_draft_stamp(chat) && !axio_draft_insert(chat, 1, "bad", 3),
            "a source file took dictated words");
        load(chat, "Hold here", 3, "words");
        expect(axio_draft_insert(chat, axio_draft_stamp(chat), " explain this.", 14), "dictation failed");
        expect(shows(chat, @"Hold here explain this."), "dictation lost its place");
        undo(chat);
        expect(shows(chat, @"Hold here"), "separator must undo with the words");
        textView(chat).selectedRange=NSMakeRange(5,4);
        expect(axio_draft_insert(chat, axio_draft_stamp(chat), "there", 5), "replace failed");
        expect(shows(chat, @"Hold there"), "selection replacement added a space");

        axio_return_sends(chat, true);
        for (NSString *lines in @[@"\none\ntwo\n", @"\r\none\r\ntwo\r\n"]) {
            NSString *whole=[@"Read this:" stringByAppendingString:lines];
            load(chat, "Read this:", 3, "line breaks");
            const char *said=lines.UTF8String;
            expect(axio_draft_insert(chat, axio_draft_stamp(chat), said, strlen(said)) &&
                shows(chat, whole), "a dictated line break did not stay text");
            undo(chat);
            // A board of its own, never the clipboard.
            NSPasteboard *board=[NSPasteboard pasteboardWithUniqueName];
            [board setString:lines forType:NSPasteboardTypeString];
            expect([textView(chat) readSelectionFromPasteboard:board type:NSPasteboardTypeString] &&
                shows(chat, whole), "a pasted line break did not stay text");
            [board releaseGlobally];
        }
        axio_return_sends(chat, false);

        load(chat, "A", 3, "typing");
        expect(axio_draft_insert(chat, axio_draft_stamp(chat), "B", 1), "insert failed");
        expect(!textView(chat).undoManager.groupingLevel, "dictation left a group open");
        enterText(chat, @"C");
        undo(chat);
        expect(shows(chat, @"AB"), "undo combined typing with dictation");
        undo(chat);
        expect(shows(chat, @"A"), "second undo did not remove dictation");

        load(chat, "🌊 old", 3, "dictation");
        axio_text_focus(chat);
        textView(chat).selectedRange=NSMakeRange(3,3);
        uint64_t stamp=axio_draft_stamp(chat);
        const char *phrase="send now 🐚";
        expect(stamp && axio_draft_insert(chat, stamp, phrase, strlen(phrase)), "dictation rejected");
        expect(shows(chat, @"🌊 send now 🐚"), "dictation replaced wrong text");
        expect(!axio_draft_insert(chat, stamp, phrase, strlen(phrase)), "duplicate final");
        expect(!textView(chat).undoManager.groupingLevel, "insertion left a group open");
        undo(chat);
        expect(shows(chat, @"🌊 old"), "dictation was not one edit");
        redo(chat);
        expect(shows(chat, @"🌊 send now 🐚"), "redo lost transcript");
        stamp=axio_draft_stamp(chat);
        textView(chat).selectedRange=NSMakeRange(0,0);
        expect(!axio_draft_insert(chat, stamp, phrase, strlen(phrase)), "selection moved");
        stamp=axio_draft_stamp(chat);
        // Typing follows the redo in a new event, without an application loop.
        [textView(chat).undoManager beginUndoGrouping];
        enterText(chat, @"x");
        undo(chat);
        expect(!axio_draft_insert(chat, stamp, phrase, strlen(phrase)), "edited then undid");
        stamp=axio_draft_stamp(chat);
        axio_text_focus(file);
        expect(!axio_draft_stamp(file) && !axio_draft_stamp(chat), "wrong target");
        axio_text_focus(chat);
        expect(!axio_draft_insert(chat, stamp, phrase, strlen(phrase)), "focus left and returned");
        stamp=axio_draft_stamp(chat);
        load(chat, "🌊 send now 🐚", 3, "another draft");
        expect(!axio_draft_insert(chat, stamp, phrase, strlen(phrase)), "draft changed");

        load(file, "one\r\n  🌊\r\nthree", 1, "indent");
        axio_text_focus(file);
        AxioTextView *code=textView(file);
        code.selectedRange=NSMakeRange(0,11);
        [code insertTab:nil];
        expect(shows(file,@"  one\r\n    🌊\r\nthree"), "indent only selected lines, preserve CRLF");
        expect(NSEqualRanges(code.selectedRange,NSMakeRange(0,15)), "keep selected lines");
        [code insertBacktab:nil];
        expect(shows(file,@"one\r\n  🌊\r\nthree"), "outdent both lines");
        undo(file);
        expect(shows(file,@"  one\r\n    🌊\r\nthree"), "one undo for outdent");
        undo(file);
        expect(shows(file,@"one\r\n  🌊\r\nthree"), "one undo for indent");
        load(file,"one\r  two\rthree",1,"partial-indent");
        code.selectedRange=NSMakeRange(1,6);
        [code insertTab:nil];
        expect(shows(file,@"  one\r    two\rthree"), "indent only two CR lines");
        undo(file);
        expect(NSEqualRanges(code.selectedRange, NSMakeRange(1,6)), "indent undo lost partial selection");
        redo(file);
        expect(NSEqualRanges(code.selectedRange, NSMakeRange(0,14)), "indent redo lost line selection");
        expect(!axio_edit_lines(file,code.revision-1,0,3,"abc",3,0,0), "refuse stale line edits");
        expect(!axio_edit_lines(chat,textView(chat).revision,0,1,"x",1,0,0), "refuse a prompt");
        [code setMarkedText:@"文" selectedRange:NSMakeRange(1,0) replacementRange:NSMakeRange(0,0)];
        expect(!axio_edit_lines(file,code.revision,0,1,"x",1,0,0), "refuse line edits during composition");
        [code unmarkText];
        load(file,"    x\n ",1,"spaces");
        [code insertTab:nil];
        expect(shows(file,@"    x\n    "), "advance to next space indent");
        [code insertBacktab:nil];
        expect(shows(file,@"    x\n") && code.selectedRange.location==6, "outdent caret");
        load(file,"\tx",1,"tabs");
        [code insertNewline:nil];
        expect(shows(file,@"\tx\n\t"), "new lines should inherit tabs");
        undo(file);
        expect(shows(file,@"\tx"), "one undo for line and indentation");
        load(file,"  one\r\ntwo",1,"crlf");
        code.selectedRange=NSMakeRange(5,0);
        [code insertNewline:nil];
        expect(shows(file,@"  one\r\n  \r\ntwo"), "preserve newline style");
        NSScrollView *pane=(__bridge NSScrollView *)file;
        expect(pane.rulersVisible && pane.hasVerticalRuler, "source should have line numbers");
        load(file,"fn visible_text() {\n    // readable even with a gutter\n}",1,"gutter");
        [pane layoutSubtreeIfNeeded];
        NSBitmapImageRep *image=[pane bitmapImageRepForCachingDisplayInRect:pane.bounds];
        [pane cacheDisplayInRect:pane.bounds toBitmapImageRep:image];
        BOOL ink=NO;
        for (NSInteger y=0; y<image.pixelsHigh && !ink; y+=2)
            for (NSInteger x=image.pixelsWide/6; x<image.pixelsWide/2 && !ink; x+=2)
                ink=[image colorAtX:x y:y].blueComponent>.65;
        expect(ink, "line number gutter covered the source");
        load(file,"\xEF\xBB\xBF" "port\nport",1,"signature");
        expect(shows(file,@"\uFEFFport\nport"),"loading changed the leading UTF-8 signature");
        expect(axio_edit_lines(file,axio_revision(file),0,10,"\xEF\xBB\xBF" "dock\ndock",12,1,1),
               "replacement with a UTF-8 signature refused");
        expect(shows(file,@"\uFEFFdock\ndock"),"replacement dropped the leading UTF-8 signature");
        undo(file);
        expect(shows(file,@"\uFEFFport\nport"),"undo changed the leading UTF-8 signature");
        load(file,"+ review",2,"");
        [code insertTab:nil];
        expect(!pane.rulersVisible && shows(file,@"+ review"), "review remains reader only");
        expect(!((__bridge NSScrollView *)chat).rulersVisible, "no numbers on prompt");

        // Old histories are dropped, and their buffers still open cleanly.
        for (int i = 0; i < 80; i++) {
            NSString *key = [NSString stringWithFormat:@"file %d", i];
            load(file, "text", 1, key.UTF8String);
            enterText(file, @"!");
        }
        load(file, "text!", 1, "file 0");
        undo(file);
        expect(shows(file, @"text!"), "an evicted history was applied");
        load(file, "text!", 1, "file 79");
        undo(file);
        expect(shows(file, @"text"), "a recent history was dropped");

        axio_text_release(field);
        axio_text_release(file);
        axio_text_release(chat);
        puts("TextViewUndo passed");
    }
}
