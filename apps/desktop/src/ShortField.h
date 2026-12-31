#import <AppKit/AppKit.h>

static void wrapLines(NSTextView *text, BOOL wrap) {
    NSScrollView *pane=text.enclosingScrollView;
    if (wrap==text.textContainer.widthTracksTextView) return;
    pane.hasHorizontalScroller=!wrap;
    text.horizontallyResizable=!wrap;
    text.autoresizingMask=wrap?NSViewWidthSizable:NSViewNotSizable;
    text.textContainer.widthTracksTextView=wrap;
    if (wrap) [text setFrameSize:NSMakeSize(pane.contentSize.width,text.frame.size.height)];
    else text.textContainer.containerSize=NSMakeSize(CGFLOAT_MAX,CGFLOAT_MAX);
    [text sizeToFit];
    [text scrollRangeToVisible:text.selectedRange];
}

// Most short fields keep one line, which moves sideways with the caret and has
// no room for a scroll bar. The same view can show a text that wraps next.
static void keepOneLine(NSTextView *text, BOOL one) {
    wrapLines(text,!one);
    text.enclosingScrollView.hasHorizontalScroller=NO;
    text.enclosingScrollView.hasVerticalScroller=!one;
}

// Measure wrapped lines in the real container. An empty final line lives
// outside usedRect, including the caret just after a trailing newline.
static double linesHeight(NSTextView *text, double *line) {
    NSLayoutManager *layout=text.layoutManager;
    *line=ceil([layout defaultLineHeightForFont:text.font]);
    NSRect visible=NSMakeRect(0, 0, text.textContainer.containerSize.width, 8 * *line);
    [layout ensureLayoutForBoundingRect:visible inTextContainer:text.textContainer];
    CGFloat used=NSMaxY([layout usedRectForTextContainer:text.textContainer]);
    if (layout.extraLineFragmentTextContainer==text.textContainer)
        used=MAX(used, NSMaxY(layout.extraLineFragmentRect));
    return ceil(MAX(*line, used));
}

// The app gives each short field its own height. Text that fits stands in the
// middle of it, on one line or more, and can't be scrolled. Longer text starts
// where it does in a field of 32 points.
static void placeLines(NSTextView *text) {
    double line, used=linesHeight(text,&line);
    CGFloat height=text.enclosingScrollView.contentSize.height;
    CGFloat room=used<=height ? height-used : 32-line;
    text.textContainerInset=NSMakeSize(4,floor(room/2));
    [text sizeToFit];
}

// Another size can leave the caret's line cut or out of sight. The app can also
// give a field the size it has, which leaves the text where a wheel brought it.
static void resizeLines(NSTextView *text, NSSize old) {
    placeLines(text);
    if (!NSEqualSizes(old,text.enclosingScrollView.frame.size))
        [text scrollRangeToVisible:text.selectedRange];
}

// AppKit counts a caret at the very edge of a field as in view, where nobody
// sees it. Keep the space there that the ends of the text have.
static void clearEdge(NSTextView *text, NSRange at) {
    if (at.length || text.textContainer.widthTracksTextView) return;
    NSUInteger count;
    NSRectArray caret=[text.layoutManager rectArrayForCharacterRange:at withinSelectedCharacterRange:at
        inTextContainer:text.textContainer rectCount:&count];
    NSPoint origin=text.textContainerOrigin;
    if (count) [text scrollRectToVisible:NSInsetRect(NSOffsetRect(caret[0],origin.x,origin.y),
        -origin.x-text.textContainer.lineFragmentPadding,0)];
}
