#import <AppKit/AppKit.h>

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
