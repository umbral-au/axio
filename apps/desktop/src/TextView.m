#import "Match.h"
#import "TextScale.h"
#import <objc/runtime.h>

extern void axio_text_changed(void *context, bool edited);
extern bool axio_names_picture(const char *path);

// The undo stack and reading position of one buffer while another is shown.
@interface AxioHistory : NSObject
@property(nonatomic) NSUndoManager *manager;
@property(nonatomic, copy) NSString *text;
@property(nonatomic) NSPoint scroll;
@property(nonatomic) NSRange selection;
@property(nonatomic, copy) NSString *combineBase;
@end
@implementation AxioHistory
@end

@interface AxioTextView : NSTextView
@property(nonatomic) void *context;
@property(nonatomic) CGFloat textScale;
@property(nonatomic) BOOL draft;
@property(nonatomic) BOOL agent;
@property(nonatomic) uint64_t stamp;
@property(nonatomic) uint64_t revision;
@property(nonatomic) uint64_t columnStamp;
@property(nonatomic) NSUInteger column;
@property(nonatomic) BOOL field;
@property(nonatomic, readonly) NSData *lineStarts;
@property(nonatomic, copy) NSData *reviewMarks;
@property(nonatomic, copy) NSArray<NSString *> *prompts;
@property(nonatomic, copy) NSString *repaired;
@property(nonatomic, copy) NSString *pendingBase;
@property(nonatomic, copy) NSString *combineBase;
@property(nonatomic, copy) NSData *fileDrop;
@property(nonatomic) uint64_t dropStamp;
@property(nonatomic) BOOL picturePasted;
@end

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

@implementation AxioTextView {
    NSUndoManager *_history;
    NSMutableDictionary<NSString *, AxioHistory *> *_histories;
    NSMutableArray<NSString *> *_recent;
    NSString *_key;
    NSUInteger _distance;
    uint64_t _recallStamp;
    NSData *_starts;
    BOOL _draggingFiles;
    NSInteger _fileSequence;
}
- (NSUndoManager *)undoManager {
    // Each editor needs its own history even when the views share a window.
    if (!_history) _history=[[NSUndoManager alloc] init];
    return _history;
}
- (void)undo:(id)sender {
    if (self.editable && self.undoManager.canUndo) [self.undoManager undo];
}
- (void)redo:(id)sender {
    if (self.editable && self.undoManager.canRedo) [self.undoManager redo];
}
// Remember the buffer being replaced, then load the next one into a
// throwaway stack so nothing done while loading is recorded as an edit.
- (void)setAside {
    _pendingBase=nil;
    _draggingFiles=NO;
    _fileDrop=nil;
    _stamp++;
    _revision++;
    _prompts=nil;
    _reviewMarks=nil;
    _starts=nil;
    _distance=0;
    [self breakUndoCoalescing];
    if (_key) {
        AxioHistory *saved=_histories[_key];
        saved.combineBase=_combineBase;
        saved.text=self.string;
        saved.scroll=self.enclosingScrollView.contentView.bounds.origin;
        saved.selection=(!self.draft && self.editable && !self.hasMarkedText && self.selectedRanges.count==1)
            ?self.selectedRange:NSMakeRange(0,0);
    }
    _key=nil;
    _combineBase=nil;
    _history=[[NSUndoManager alloc] init];
}
// Undo records edits to one exact text. Reuse a buffer's stack only when
// that text is back unchanged, since it would corrupt any other text.
- (BOOL)resume:(NSString *)key {
    if (!key.length) return NO;
    if (!_histories) {
        _histories=[NSMutableDictionary dictionary];
        _recent=[NSMutableArray array];
    }
    AxioHistory *saved=_histories[key];
    BOOL same=saved && [saved.text isEqualToString:self.string];
    if (!same) {
        saved=[[AxioHistory alloc] init];
        saved.manager=_history;
        _histories[key]=saved;
    }
    _history=saved.manager;
    _combineBase=saved.combineBase;
    _key=key;
    [_recent removeObject:key];
    [_recent addObject:key];
    while (_recent.count>64) {
        [_histories removeObjectForKey:_recent.firstObject];
        [_recent removeObjectAtIndex:0];
    }
    if (same) {
        if (!self.draft && self.editable && saved.selection.length) self.selectedRange=saved.selection;
        [self scrollPoint:saved.scroll];
    }
    return same;
}
- (void)forget:(NSString *)key {
    [_histories removeObjectForKey:key];
    [_recent removeObject:key];
    if ([key isEqualToString:_key]) {
        [self breakUndoCoalescing];
        _history=[[NSUndoManager alloc] init];
        [self resume:key];
    }
}
// A moved file keeps its undo stack, selection and scroll position.
- (void)rename:(NSString *)key to:(NSString *)next {
    if (!next.length || [key isEqualToString:next]) return;
    if ([next isEqualToString:_key]) _key=nil;
    [_histories removeObjectForKey:next];
    [_recent removeObject:next];
    AxioHistory *saved=_histories[key];
    if (!saved) return;
    _histories[next]=saved;
    [_histories removeObjectForKey:key];
    [_recent removeObject:key];
    [_recent addObject:next];
    if ([key isEqualToString:_key]) _key=next;
}
- (void)setFrameSize:(NSSize)size {
    CGFloat width=self.frame.size.width;
    [super setFrameSize:size];
    if (_agent && _context && width!=self.frame.size.width) axio_text_changed(_context, false);
}
- (void)setSelectedRanges:(NSArray<NSValue *> *)ranges affinity:(NSSelectionAffinity)affinity
              stillSelecting:(BOOL)selecting {
    if (![ranges isEqualToArray:self.selectedRanges]) {
        _stamp++;
        if (!_draft) [self.enclosingScrollView.verticalRulerView setNeedsDisplay:YES];
        if (!_draft && _context) axio_text_changed(_context,false);
    }
    [super setSelectedRanges:ranges affinity:affinity stillSelecting:selecting];
}
- (BOOL)resignFirstResponder {
    _stamp++;
    return [super resignFirstResponder];
}
// Store native UTF-16 offsets once per edit. Cursor movement only needs
// a binary search, even for a large file full of short lines.
- (NSData *)lineStarts {
    if (!_starts) {
        NSUInteger at=0;
        NSString *source=self.string;
        NSMutableData *starts=[NSMutableData dataWithBytes:&at length:sizeof(at)];
        while (at<source.length) {
            NSUInteger content;
            [source getLineStart:NULL end:&at contentsEnd:&content forRange:NSMakeRange(at,0)];
            if (content<at) [starts appendBytes:&at length:sizeof(at)];
        }
        _starts=starts;
    }
    return _starts;
}
- (void)didChangeText {
    self.repaired=nil;
    _starts=nil;
    _stamp++;
    _revision++;
    [super didChangeText];
    if (!_draft) [self.enclosingScrollView.verticalRulerView setNeedsDisplay:YES];
    if (_context) axio_text_changed(_context, true);
    [self setNeedsDisplay:YES];
}
- (void)restoreBase:(NSString *)base {
    [[self.undoManager prepareWithInvocationTarget:self] restoreBase:self.combineBase];
    self.combineBase=base;
    self.pendingBase=base;
}
// AppKit selects the entire replaced range on undo, which can be the
// whole file. Restore the saved selection only once its text is back.
- (void)restoreSelection:(NSRange)selection onUndo:(BOOL)undo {
    [[self.undoManager prepareWithInvocationTarget:self] restoreSelection:selection onUndo:undo];
    if (self.undoManager.isUndoing==undo) {
        self.selectedRange=selection;
        [self scrollRangeToVisible:selection];
    }
}
- (void)replaceRange:(NSRange)range withDraft:(NSString *)value {
    [self replaceRange:range withDraft:value fromBase:nil toBase:nil selection:NSMakeRange(NSNotFound,0)];
}
- (void)replaceRange:(NSRange)range withDraft:(NSString *)value fromBase:(NSString *)before
              toBase:(NSString *)after selection:(NSRange)selection {
    NSUndoManager *history=self.undoManager;
    // AppKit normally wraps a manual group in the current event's group.
    // Close this one here so the next keystroke gets its own undo step.
    [self breakUndoCoalescing];
    BOOL automatic=history.groupsByEvent;
    history.groupsByEvent=NO;
    [history beginUndoGrouping];
    if (selection.location!=NSNotFound) {
        [[history prepareWithInvocationTarget:self] restoreSelection:self.selectedRange onUndo:YES];
    }
    [self insertText:value replacementRange:range];
    if (before && after && [self.string isEqualToString:value]) {
        self.combineBase=after;
        [[history prepareWithInvocationTarget:self] restoreBase:before];
    }
    if (selection.location!=NSNotFound && NSMaxRange(selection)<=self.string.length) {
        self.selectedRange=selection;
        [self scrollRangeToVisible:selection];
        [[history prepareWithInvocationTarget:self] restoreSelection:selection onUndo:NO];
    }
    [history endUndoGrouping];
    history.groupsByEvent=automatic;
    [self breakUndoCoalescing];
}
- (BOOL)editingSource {
    return !_draft && self.editable && !self.hasMarkedText && self.selectedRanges.count==1;
}
// Infer a single unit from the first indented lines. Leave existing tabs alone.
- (NSString *)indentation {
    NSString *s=self.string;
    NSUInteger smallest=4;
    for (NSUInteger i=0; i<MIN(8192,s.length);) {
        NSUInteger end,content;
        [s getLineStart:NULL end:&end contentsEnd:&content forRange:NSMakeRange(i,0)];
        if ([s characterAtIndex:i]=='\t') return @"\t";
        NSUInteger j=i;
        while (j<content && [s characterAtIndex:j]==' ') j++;
        if (j<content && j-i>=2) smallest=MIN(smallest,j-i);
        i=end;
    }
    return [@"    " substringToIndex:smallest];
}
- (void)shiftIndent:(BOOL)outdent {
    NSRange selection=self.selectedRange;
    NSString *s=self.string, *unit=[self indentation];
    NSRange lines=[s lineRangeForRange:selection];
    if (!outdent && !selection.length) {
        NSUInteger column=selection.location-lines.location;
        [self replaceRange:selection withDraft:[unit substringFromIndex:column%unit.length]];
        return;
    }
    NSMutableString *value=[NSMutableString string];
    NSUInteger removed=0;
    for (NSUInteger i=lines.location; i<NSMaxRange(lines);) {
        NSUInteger end;
        [s getLineStart:NULL end:&end contentsEnd:NULL forRange:NSMakeRange(i,0)];
        NSUInteger start=i;
        if (!outdent) [value appendString:unit];
        else if ([s characterAtIndex:i]=='\t') start++;
        else while (start-i<unit.length && start<end && [s characterAtIndex:start]==' ') start++;
        removed+=start-i;
        [value appendString:[s substringWithRange:NSMakeRange(start,end-start)]];
        i=end;
    }
    if (outdent && !removed) return;
    NSRange after=selection.length ? NSMakeRange(lines.location,value.length) :
        NSMakeRange(MAX(lines.location+removed,selection.location)-removed,0);
    [self replaceRange:lines withDraft:value fromBase:nil toBase:nil selection:after];
}
- (void)insertTab:(id)sender {
    if ([self editingSource]) [self shiftIndent:NO];
    else if (self.editable) [super insertTab:sender];
}
- (void)insertBacktab:(id)sender {
    if ([self editingSource]) [self shiftIndent:YES];
    else if (self.editable) [super insertBacktab:sender];
}
- (void)insertNewline:(id)sender {
    if (![self editingSource]) { [super insertNewline:sender]; return; }
    NSString *s=self.string;
    NSRange selection=self.selectedRange;
    NSUInteger start,end,content;
    [s getLineStart:&start end:&end contentsEnd:&content forRange:NSMakeRange(selection.location,0)];
    NSUInteger i=start;
    while (i<selection.location && ([s characterAtIndex:i]==' ' || [s characterAtIndex:i]=='\t')) i++;
    if (content==end && start)
        [s getLineStart:NULL end:&end contentsEnd:&content forRange:NSMakeRange(start-1,0)];
    NSString *separator=end>content ? [s substringWithRange:NSMakeRange(content,end-content)] : @"\n";
    NSString *indent=[s substringWithRange:NSMakeRange(start,i-start)];
    [self replaceRange:selection withDraft:[separator stringByAppendingString:indent]];
}
- (BOOL)recall:(BOOL)older {
    if (!_agent || !_prompts.count || self.hasMarkedText || self.undoManager.groupingLevel ||
        self.selectedRanges.count!=1 || self.selectedRange.length) return NO;
    if (!self.string.length) _distance=0;
    else if (!_distance || _recallStamp!=_stamp) return NO;
    if ((!older && !_distance) || (older && _distance==_prompts.count)) return NO;
    _distance=older ? _distance+1 : _distance-1;
    NSString *draft=_distance ? _prompts[_prompts.count-_distance] : @"";
    [self replaceRange:NSMakeRange(0,self.string.length) withDraft:draft];
    _recallStamp=_stamp;
    return YES;
}
- (BOOL)takesPictures:(NSPasteboard *)board {
    return _draft && !_field && self.editable && !self.hasMarkedText && holdsPictures(board);
}
- (BOOL)pastePictures:(NSPasteboard *)board {
    if (![self takesPictures:board]) return NO;
    _picturePasted=YES;
    if (_context) axio_text_changed(_context,false);
    return YES;
}
- (void)paste:(id)sender {
    if (![self pastePictures:NSPasteboard.generalPasteboard]) [super paste:sender];
}
// Without this the menu item and its key are off while no text is copied.
- (BOOL)validateUserInterfaceItem:(id<NSValidatedUserInterfaceItem>)item {
    return (item.action==@selector(paste:) && [self takesPictures:NSPasteboard.generalPasteboard]) ||
        [super validateUserInterfaceItem:item];
}
- (BOOL)validateMenuItem:(NSMenuItem *)item {
    return (item.action==@selector(paste:) && [self takesPictures:NSPasteboard.generalPasteboard]) ||
        [super validateMenuItem:item];
}
- (void)moveUp:(id)sender {
    if (![self recall:YES]) [super moveUp:sender];
}
- (void)moveDown:(id)sender {
    if (![self recall:NO]) [super moveDown:sender];
}
// File drags often offer the absolute path as ordinary text too. Keep
// them out of NSTextView's automatic replacement and preserve the caret.
- (NSArray<NSPasteboardType> *)acceptableDragTypes {
    return [[super acceptableDragTypes] arrayByAddingObject:NSPasteboardTypeFileURL];
}
- (BOOL)acceptsFiles:(id<NSDraggingInfo>)sender {
    return _draggingFiles && _agent && self.editable && !_fileDrop &&
        _fileSequence==sender.draggingSequenceNumber && _dropStamp==self.stamp &&
        !self.hasMarkedText && self.selectedRanges.count==1 &&
        (sender.draggingSourceOperationMask & NSDragOperationCopy);
}
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    if (!fileDrag(sender)) return [super draggingEntered:sender];
    _draggingFiles=YES;
    _fileSequence=sender.draggingSequenceNumber;
    if (!_fileDrop) _dropStamp=self.stamp;
    if (![self acceptsFiles:sender]) {
        _draggingFiles=NO;
        return NSDragOperationNone;
    }
    [self setNeedsDisplay:YES];
    return NSDragOperationCopy;
}
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)sender {
    if (_draggingFiles || fileDrag(sender))
        return [self acceptsFiles:sender]?NSDragOperationCopy:NSDragOperationNone;
    return [super draggingUpdated:sender];
}
- (void)draggingExited:(id<NSDraggingInfo>)sender {
    if (!_draggingFiles && !fileDrag(sender)) return [super draggingExited:sender];
    _draggingFiles=NO;
    [self setNeedsDisplay:YES];
}
- (BOOL)prepareForDragOperation:(id<NSDraggingInfo>)sender {
    if (_draggingFiles || fileDrag(sender)) return [self acceptsFiles:sender];
    return [super prepareForDragOperation:sender];
}
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    if (!_draggingFiles && !fileDrag(sender)) return [super performDragOperation:sender];
    BOOL accept=[self acceptsFiles:sender];
    _draggingFiles=NO;
    [self setNeedsDisplay:YES];
    if (!accept) return NO;
    NSArray<NSPasteboardItem *> *items=sender.draggingPasteboard.pasteboardItems;
    NSMutableArray *paths=[NSMutableArray array];
    if (items.count<=16) {
        for (NSPasteboardItem *item in items) {
            NSString *name=[item stringForType:NSPasteboardTypeFileURL];
            NSURL *url=name.length && name.length<=16384?[NSURL URLWithString:name]:nil;
            if (!url.isFileURL || (url.host.length && ![url.host isEqualToString:@"localhost"]) ||
                url.query || url.fragment || !url.path.length || url.path.length>4096) {
                [paths removeAllObjects];
                break;
            }
            [paths addObject:url.path];
        }
    }
    if (![self isEditable] || self.stamp!=_dropStamp || self.hasMarkedText) return NO;
    _fileDrop=[NSJSONSerialization dataWithJSONObject:paths options:0 error:NULL];
    if (_context) axio_text_changed(_context,false);
    return _fileDrop && paths.count;
}
- (void)drawRect:(NSRect)rect {
    [super drawRect:rect];
    if (_draggingFiles && _dropStamp==self.stamp) {
        [NSColor.controlAccentColor setFill];
        NSFrameRectWithWidth(self.visibleRect,2);
    }
    if (_draft && !self.string.length) {
#if AXIO_VOICE_LOCAL
        NSString *prompt = @"Write a draft or ask a question…";
#else
        NSString *prompt = @"Ask Axio about this project…";
#endif
        NSString *placeholder=_agent?prompt:[self.accessibilityLabel isEqual:@"Draft"]?@"Write a note or start a prompt…":self.accessibilityLabel;
        [placeholder drawAtPoint:NSMakePoint(_field?9:16, _field?7:12)
            withAttributes:@{NSFontAttributeName:self.font,
               NSForegroundColorAttributeName:[NSColor colorWithWhite:.62 alpha:1]}];
    }
}
@end

static NSUInteger lineAt(NSData *lines, NSUInteger cursor) {
    const NSUInteger *starts=lines.bytes;
    NSUInteger left=0, right=lines.length/sizeof(NSUInteger);
    while (left<right) {
        NSUInteger mid=(left+right)/2;
        if (starts[mid]<=cursor) left=mid+1;
        else right=mid;
    }
    return left;
}

// Mirrors project::Review. The high bit marks a line without a terminator.
static NSString *reviewLabel(uint8_t mark) {
    NSString *sign=(mark&0x7f)=='+'?@"+":(mark&0x7f)=='-'?@"−":@"";
    return mark&0x80?[sign stringByAppendingString:@" EOF"]:sign;
}
static NSColor *reviewInk(uint8_t mark) {
    switch (mark&0x7f) {
        case '+': return [NSColor colorWithSRGBRed:.58 green:.92 blue:.74 alpha:1];
        case '-': return [NSColor colorWithSRGBRed:1 green:.68 blue:.69 alpha:1];
        default: return [NSColor colorWithWhite:.68 alpha:1];
    }
}

@interface AxioLines : NSRulerView
@end
@implementation AxioLines
- (BOOL)isFlipped { return YES; }
- (void)drawHashMarksAndLabelsInRect:(NSRect)dirty {
    AxioTextView *text=(AxioTextView *)self.clientView;
    if (!text) return;
    [text.backgroundColor setFill];
    // A ruler may receive the scroll view's entire dirty rectangle.
    NSRectFill(NSIntersectionRect(self.bounds,dirty));
    NSLayoutManager *layout=text.layoutManager;
    NSPoint origin=text.textContainerOrigin;
    // A clipped or temporarily detached native layer can have an empty
    // visibleRect while AppKit paints the full scroll view during a resize.
    NSClipView *clip=self.scrollView.contentView;
    NSRect visible=NSOffsetRect([text convertRect:clip.bounds fromView:clip],-origin.x,-origin.y);
    NSRange glyphs=[layout glyphRangeForBoundingRect:visible inTextContainer:text.textContainer];
    NSRange chars=[layout characterRangeForGlyphRange:glyphs actualGlyphRange:NULL];
    NSData *lines=text.lineStarts;
    const NSUInteger *starts=lines.bytes;
    NSUInteger current=lineAt(lines,text.selectedRange.location);
    NSFont *font=[NSFont monospacedDigitSystemFontOfSize:11*text.textScale weight:NSFontWeightRegular];
    for (NSUInteger i=lineAt(lines,chars.location)-1; i<lines.length/sizeof(NSUInteger); i++) {
        NSUInteger start=starts[i];
        if (start>NSMaxRange(chars)) break;
        NSRect box=start==text.string.length ? layout.extraLineFragmentRect :
            [layout lineFragmentRectForGlyphAtIndex:[layout glyphIndexForCharacterAtIndex:start] effectiveRange:NULL];
        NSPoint point=[self convertPoint:NSMakePoint(0,NSMidY(box)+origin.y) fromView:text];
        NSString *label;
        NSColor *ink;
        if (text.reviewMarks) {
            if (i>=text.reviewMarks.length) break;
            uint8_t tag=((const uint8_t *)text.reviewMarks.bytes)[i];
            label=reviewLabel(tag);
            if (!label.length) continue;
            ink=reviewInk(tag);
        } else {
            label=[NSString stringWithFormat:@"%lu",i+1];
            ink=i+1==current ? text.insertionPointColor : [NSColor colorWithWhite:.57 alpha:1];
        }
        NSDictionary *style=@{NSFontAttributeName:font, NSForegroundColorAttributeName:ink};
        NSSize size=[label sizeWithAttributes:style];
        [label drawAtPoint:NSMakePoint(self.bounds.size.width-size.width-3,floor(point.y-size.height/2))
            withAttributes:style];
    }
}
@end

// The app owns one workspace window. A Dock Quit otherwise goes straight
// to applicationWillTerminate:, too late to ask about unsaved work.
static __weak NSWindow *workspaceWindow;

static NSApplicationTerminateReply checkWorkspace(id self, SEL cmd, NSApplication *app) {
    NSWindow *window = workspaceWindow;
    id<NSWindowDelegate> owner = window.delegate;
    // GPUI detaches the delegate before its own approved termination.
    if (![owner respondsToSelector:@selector(windowShouldClose:)]) return NSTerminateNow;
    if (window.attachedSheet) return NSTerminateCancel;
    if ([owner windowShouldClose:window]) return NSTerminateNow;
    if (app.hidden) [app unhide:nil];
    if (window.miniaturized) [window deminiaturize:nil];
    return NSTerminateCancel;
}

static void watchWorkspace(NSWindow *window) {
    if (!window || workspaceWindow == window || !NSApp.delegate) return;
    SEL selector = @selector(applicationShouldTerminate:);
    Class delegate = object_getClass(NSApp.delegate);
    // Supply the missing optional method only. Never replace a platform hook.
    if (![NSApp.delegate respondsToSelector:selector]) {
        struct objc_method_description method = protocol_getMethodDescription(
            @protocol(NSApplicationDelegate), selector, NO, YES);
        if (!method.types || !class_addMethod(delegate, selector, (IMP)checkWorkspace, method.types))
            return;
    } else if (class_getMethodImplementation(delegate, selector) != (IMP)checkWorkspace) {
        return;
    }
    workspaceWindow = window;
}

@interface AxioScroll : NSScrollView
@end
@implementation AxioScroll
- (void)viewDidMoveToWindow {
    [super viewDidMoveToWindow];
    watchWorkspace(self.window);
}
- (BOOL)acceptsFirstResponder {return YES;}
- (BOOL)becomeFirstResponder {
    // AppKit may undo a nested makeFirstResponder: while activating a window.
    // Forward after it settles, unless focus has moved somewhere else.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (self.window.firstResponder==self) [self.window makeFirstResponder:self.documentView];
    });
    return YES;
}
@end

static AxioTextView *textView(void *view) {
    return (AxioTextView *)((__bridge NSScrollView *)view).documentView;
}

void *axio_text_create(void *context) {
    AxioScroll *scroll=[[AxioScroll alloc] initWithFrame:NSMakeRect(0,0,500,120)];
    scroll.hasVerticalScroller=YES;
    scroll.autohidesScrollers=YES;
    scroll.appearance=[NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    scroll.borderType=NSNoBorder;
    AxioTextView *text=[[AxioTextView alloc] initWithFrame:scroll.contentView.bounds];
    text.textScale=1;
    text.context=context;
    text.richText=NO;
    text.importsGraphics=NO;
    text.allowsUndo=YES;
    text.automaticQuoteSubstitutionEnabled=NO;
    text.automaticDashSubstitutionEnabled=NO;
    text.automaticTextReplacementEnabled=NO;
    text.automaticSpellingCorrectionEnabled=NO;
    text.automaticLinkDetectionEnabled=NO;
    text.continuousSpellCheckingEnabled=NO;
    text.textContainerInset=NSMakeSize(11,12);
    text.minSize=NSMakeSize(0,0);
    text.maxSize=NSMakeSize(CGFLOAT_MAX,CGFLOAT_MAX);
    text.verticallyResizable=YES;
    text.horizontallyResizable=NO;
    text.autoresizingMask=NSViewWidthSizable;
    text.textContainer.containerSize=NSMakeSize(scroll.contentSize.width,CGFLOAT_MAX);
    text.textContainer.widthTracksTextView=YES;
    text.insertionPointColor=[NSColor colorWithSRGBRed:.51 green:.71 blue:1 alpha:1];
    scroll.documentView=text;
    return (__bridge_retained void *)scroll;
}

void axio_text_release(void *view) {
    textView(view).context=NULL;
    CFRelease(view);
}
// A text service may leave an isolated surrogate. Keep the UTF-16 offsets
// and the editor's undo state intact while exporting valid UTF-8 to Rust.
static NSString *exportText(AxioTextView *text, size_t *length) {
    NSString *value=text.string;
    NSUInteger bytes=[value lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    if (length) *length=bytes;
    if (!value.length || bytes) return value;
    NSMutableString *copy=[value mutableCopy];
    for (NSUInteger i=0;i<value.length;i++) {
        unichar unit=[value characterAtIndex:i];
        if (CFStringIsSurrogateHighCharacter(unit)) {
            if (i+1<value.length && CFStringIsSurrogateLowCharacter([value characterAtIndex:i+1])) {
                i++;
                continue;
            }
        } else if (!CFStringIsSurrogateLowCharacter(unit)) continue;
        [copy replaceCharactersInRange:NSMakeRange(i,1) withString:@"�"];
    }
    text.repaired=copy;
    if (length) *length=[text.repaired lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    return text.repaired;
}
const char *axio_text_get(void *view,size_t *length) {
    NSString *value=exportText(textView(view),length);
    return value.UTF8String;
}
void axio_text_focus(void *view) {
    AxioTextView *text=textView(view);
    if (text.window && text.window.firstResponder!=text) [text.window makeFirstResponder:text];
}
// Measure wrapped lines in the real container. An empty final line lives
// outside usedRect, including the caret just after a trailing newline.
double axio_text_height(void *view, double *line) {
    AxioTextView *text=textView(view);
    NSLayoutManager *layout=text.layoutManager;
    *line=ceil([layout defaultLineHeightForFont:text.font]);
    NSRect visible=NSMakeRect(0, 0, text.textContainer.containerSize.width, 8 * *line);
    [layout ensureLayoutForBoundingRect:visible inTextContainer:text.textContainer];
    CGFloat used=NSMaxY([layout usedRectForTextContainer:text.textContainer]);
    if (layout.extraLineFragmentTextContainer==text.textContainer)
        used=MAX(used, NSMaxY(layout.extraLineFragmentRect));
    return ceil(MAX(*line, used));
}

// A file panel takes focus. Only a change of buffer or content invalidates
// recovery, unlike dictation which also depends on the insertion point.
uint64_t axio_revision(void *view) { return textView(view).revision; }
bool axio_recover(void *view, uint64_t revision, const char *s, size_t length) {
    AxioTextView *text=textView(view);
    if (!revision || revision!=text.revision || !text.editable || text.field ||
        (text.draft && text.string.length) || text.hasMarkedText ||
        text.undoManager.groupingLevel || !length) return false;
    NSString *value=axioBufferText(s,length);
    if (!value) return false;
    [text replaceRange:NSMakeRange(0,text.string.length) withDraft:value];
    return [text.string isEqualToString:value];
}

bool axio_edit_lines(void *view, uint64_t revision, size_t start, size_t end,
                     const char *s, size_t length, size_t anchor, size_t caret) {
    AxioTextView *text=textView(view);
    if (![text editingSource] || text.field || text.undoManager.groupingLevel ||
        revision!=text.revision || start>end || end>text.string.length) return false;
    NSString *value=axioBufferText(s,length);
    if (!value || anchor>caret || caret>text.string.length-(end-start)+value.length) return false;
    NSRange range=NSMakeRange(start,end-start), selection=NSMakeRange(anchor,caret-anchor);
    if ([[text.string substringWithRange:range] isEqualToString:value]) {
        text.selectedRange=selection;
        [text scrollRangeToVisible:selection];
        return true;
    }
    [text replaceRange:range withDraft:value fromBase:nil toBase:nil selection:selection];
    return text.revision!=revision;
}

// A combined edit changes which disk contents the next Save may replace.
// Carry that change in the same undo group as the text replacement.
bool axio_combine(void *view, const char *s, const char *original, const char *disk, size_t start, size_t end) {
    AxioTextView *text=textView(view);
    if (![text editingSource] || text.field || text.undoManager.groupingLevel) return false;
    NSString *value=axioBufferText(s,strlen(s));
    NSString *before=axioBufferText(original,strlen(original));
    NSString *after=axioBufferText(disk,strlen(disk));
    if (!value.length || !before || !after || start>end || end>value.length ||
        [text.string isEqualToString:value]) return false;
    [text replaceRange:NSMakeRange(0,text.string.length) withDraft:value fromBase:before toBase:after
              selection:NSMakeRange(start,end-start)];
    return [text.string isEqualToString:value];
}

void axio_mark_saved(void *view) {
    AxioTextView *text=textView(view);
    if (text.combineBase) text.combineBase=text.string;
}

bool axio_take_picture(void *view) {
    AxioTextView *text=textView(view);
    BOOL pasted=text.picturePasted;
    text.picturePasted=NO;
    return pasted;
}

// The foreground loop first asks for the length, then consumes the bytes.
size_t axio_take_drop(void *view, void *buffer, size_t capacity) {
    AxioTextView *text=textView(view);
    NSData *drop=text.fileDrop;
    if (!drop) return 0;
    if (text.dropStamp!=text.stamp || !text.agent || !text.editable || text.hasMarkedText) {
        text.fileDrop=nil;
        return 0;
    }
    if (!buffer) return drop.length;
    text.fileDrop=nil;
    if (drop.length>capacity) return 0;
    [drop getBytes:buffer length:drop.length];
    return drop.length;
}

const char *axio_take_base(void *view) {
    AxioTextView *text=textView(view);
    NSString *base=text.pendingBase;
    if (!base) return NULL;
    text.repaired=base;
    text.pendingBase=nil;
    return base.UTF8String;
}

// A result belongs to one uninterrupted selection in a focused prompt.
// Moving away and back, including undo, cannot revive a stale result.
// The scratchpad takes words as well as a prompt does.
static bool takesWords(AxioTextView *text) {
    return text.draft && !text.field && text.editable;
}
uint64_t axio_draft_stamp(void *view) {
    AxioTextView *text=textView(view);
    return takesWords(text) && text.window.firstResponder==text &&
        !text.hasMarkedText && text.selectedRanges.count==1 ? text.stamp : 0;
}
bool axio_draft_insert(void *view, uint64_t stamp, const char *s, size_t length) {
    if (!stamp || stamp!=axio_draft_stamp(view) || !length) return false;
    AxioTextView *text=textView(view);
    NSString *value=axioBufferText(s,length);
    NSUndoManager *history=text.undoManager;
    if (!value || history.groupingLevel) return false;
    [text replaceRange:text.selectedRange withDraft:value];
    return text.stamp!=stamp;
}
// A picker borrows focus from the prompt. Its destination is a range
// in a particular revision, independent of the dictation focus stamp.
bool axio_prompt_range(void *view, size_t *start, size_t *end) {
    AxioTextView *text=textView(view);
    if (!takesWords(text) || text.hasMarkedText || text.selectedRanges.count!=1) return false;
    NSRange range=text.selectedRange;
    *start=[[text.string substringToIndex:range.location] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    *end=*start+[[text.string substringWithRange:range] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    return true;
}
bool axio_complete_path(void *view, uint64_t revision, size_t start, const char *s, size_t length) {
    AxioTextView *text=textView(view);
    if (!text.agent || !text.editable || text.hasMarkedText || text.selectedRanges.count!=1 ||
        text.revision!=revision || text.undoManager.groupingLevel || !length) return false;
    NSRange range=text.selectedRange;
    if (start>range.location || NSMaxRange(range)>text.string.length) return false;
    NSString *value=axioBufferText(s,length);
    if (!value) return false;
    [text replaceRange:NSMakeRange(start,NSMaxRange(range)-start) withDraft:value fromBase:nil toBase:nil
              selection:NSMakeRange(start+value.length,0)];
    return text.revision!=revision;
}
bool axio_selection(void *view, size_t *start, size_t *end) {
    AxioTextView *text=textView(view);
    if (text.hasMarkedText || text.selectedRanges.count!=1 || !text.selectedRange.length) return false;
    NSRange selection=text.selectedRange;
    NSString *value=exportText(text,NULL);
    *start=[[value substringToIndex:selection.location] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    *end=*start+[[value substringWithRange:selection] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    return true;
}
bool axio_append_context(void *view, const char *s, size_t length) {
    AxioTextView *text=textView(view);
    if (!text.agent || !text.editable || text.hasMarkedText || text.undoManager.groupingLevel || !length) return false;
    NSString *value=axioBufferText(s,length);
    if (!value) return false;
    uint64_t stamp=text.stamp;
    [text replaceRange:NSMakeRange(text.string.length,0) withDraft:value];
    return text.stamp!=stamp;
}
void axio_prompt_history(void *view,const char *bytes,size_t length) {
    NSData *data=[NSData dataWithBytes:bytes length:length];
    textView(view).prompts=[NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
}
void axio_text_history(bool redo) {
    NSResponder *target=NSApp.keyWindow.firstResponder;
    if ([target isKindOfClass:AxioTextView.class])
        [target tryToPerform:redo ? @selector(redo:) : @selector(undo:) with:nil];
}
size_t axio_cursor(void *view) {return textView(view).selectedRange.location;}
bool axio_viewport(void *view, size_t *at, double *clipped, double *left) {
    AxioTextView *text=textView(view);
    NSClipView *clip=text.enclosingScrollView.contentView;
    if (text.draft || !text.editable || text.hasMarkedText || NSIsEmptyRect(clip.bounds) ||
        !text.string.length) return false;
    NSLayoutManager *layout=text.layoutManager;
    CGFloat y=NSMinY(clip.bounds)-text.textContainerOrigin.y;
    NSUInteger glyph=[layout glyphIndexForPoint:NSMakePoint(0,MAX(0,y))
        inTextContainer:text.textContainer fractionOfDistanceThroughGlyph:NULL];
    if (glyph>=layout.numberOfGlyphs) return false;
    NSRange row;
    NSRect box=[layout lineFragmentRectForGlyphAtIndex:glyph effectiveRange:&row];
    *at=[layout characterIndexForGlyphAtIndex:row.location];
    *clipped=y-NSMinY(box);
    *left=NSMinX(clip.bounds);
    return true;
}
void axio_restore_viewport(void *view, size_t at, double clipped, double left) {
    AxioTextView *text=textView(view);
    if (text.draft || !text.editable || text.hasMarkedText || at>text.string.length) return;
    NSLayoutManager *layout=text.layoutManager;
    [layout ensureLayoutForTextContainer:text.textContainer];
    NSRect box=at==text.string.length ? layout.extraLineFragmentRect :
        [layout lineFragmentRectForGlyphAtIndex:[layout glyphIndexForCharacterAtIndex:at] effectiveRange:NULL];
    if (NSIsEmptyRect(box)) return;
    // NSTextView can adjust scrollPoint: to a different line. Restore the
    // clip view directly so even a partially visible row stays put.
    NSScrollView *scroll=text.enclosingScrollView;
    NSClipView *clip=scroll.contentView;
    NSRect target=clip.bounds;
    target.origin=NSMakePoint(left, NSMinY(box)+text.textContainerOrigin.y+clipped);
    [clip scrollToPoint:[clip constrainBoundsRect:target].origin];
    [scroll reflectScrolledClipView:clip];
}
bool axio_location(void *view, size_t *start, size_t *end) {
    AxioTextView *text=textView(view);
    if (text.draft || !text.editable || text.hasMarkedText || text.selectedRanges.count!=1) return false;
    NSRange range=text.selectedRange;
    *start=range.location;
    *end=NSMaxRange(range);
    return true;
}
bool axio_restore_location(void *view, size_t start, size_t end) {
    AxioTextView *text=textView(view);
    NSString *s=text.string;
    if (text.draft || !text.editable || text.hasMarkedText || start>end || end>s.length) return false;
    if ((start<s.length && [s rangeOfComposedCharacterSequenceAtIndex:start].location!=start) ||
        (end<s.length && [s rangeOfComposedCharacterSequenceAtIndex:end].location!=end)) return false;
    text.selectedRange=NSMakeRange(start,end-start);
    [text scrollRangeToVisible:text.selectedRange];
    return true;
}
size_t axio_current_line(void *view) {
    return lineAt(textView(view).lineStarts,axio_cursor(view));
}
size_t axio_current_column(void *view) {
    AxioTextView *text=textView(view);
    if (text.column && text.columnStamp==text.stamp) return text.column;
    NSUInteger start=((const NSUInteger *)text.lineStarts.bytes)[axio_current_line(view)-1];
    __block NSUInteger column=1;
    [text.string enumerateSubstringsInRange:NSMakeRange(start,axio_cursor(view)-start)
        options:NSStringEnumerationByComposedCharacterSequences|NSStringEnumerationSubstringNotRequired
        usingBlock:^(NSString *part,NSRange range,NSRange whole,BOOL *stop){ column++; }];
    text.columnStamp=text.stamp;
    text.column=column;
    return column;
}

// Build a bounded result first. AppKit then receives a single undoable edit.
// A single replacement only acts on an exact, currently selected match.
NSInteger axio_replace(void *view,const char *s,size_t length,const char *bytes,size_t size,bool all,AxioMatch options) {
    AxioTextView *text=textView(view);
    if (text.draft || !text.editable || text.hasMarkedText || text.undoManager.groupingLevel) return -1;
    const NSUInteger limit=1024*1024;
    if (size>limit || memchr(bytes,0,size)) return -2;
    NSString *query=axioBufferText(s,length);
    NSString *value=axioBufferText(bytes,size);
    if (!value || !query.length) return 0;
    size_t sourceBytes;
    NSString *source=exportText(text,&sourceBytes);
    NSRange range=text.selectedRange;
    NSUInteger at=0, count=0, copied=0;
    NSMutableString *result=[NSMutableString string];
    while (at<source.length) {
        NSRange hit=nextMatch(source,query,at,options);
        if (hit.location==NSNotFound) break;
        at=NSMaxRange(hit);
        if (!all && !NSEqualRanges(hit,range)) continue;
        count++;
        if (!all) break;
        if (count==1) range.location=copied=hit.location;
        @autoreleasepool {
            [result appendString:[source substringWithRange:NSMakeRange(copied,hit.location-copied)]];
            [result appendString:value];
        }
        if (result.length>limit) return -2;
        copied=at;
    }
    if (!count) return 0;
    if (all) {
        range.length=copied-range.location;
        value=result;
    }
    NSUInteger kept=sourceBytes-
        [[source substringWithRange:range] lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    if (kept+[value lengthOfBytesUsingEncoding:NSUTF8StringEncoding]>limit) return -2;
    [text replaceRange:range withDraft:value fromBase:nil toBase:nil
             selection:NSMakeRange(range.location+value.length,0)];
    [text scrollRangeToVisible:text.selectedRange];
    return count;
}

bool axio_jump_to(void *view,size_t line,size_t column) {
    AxioTextView *text=textView(view);
    NSData *lines=text.lineStarts;
    if (!line || !column || line>lines.length/sizeof(NSUInteger)) return false;
    __block NSUInteger pos=((const NSUInteger *)lines.bytes)[line-1];
    if (column>1) {
        NSUInteger end;
        [text.string getLineStart:NULL end:NULL contentsEnd:&end forRange:NSMakeRange(pos,0)];
        __block NSUInteger remaining=column-1;
        [text.string enumerateSubstringsInRange:NSMakeRange(pos,end-pos)
            options:NSStringEnumerationByComposedCharacterSequences|NSStringEnumerationSubstringNotRequired
            usingBlock:^(NSString *part,NSRange range,NSRange whole,BOOL *stop){
                pos=NSMaxRange(range);
                *stop=--remaining==0;
            }];
        if (remaining) return false;
    }
    text.selectedRange=NSMakeRange(pos,0);
    [text scrollRangeToVisible:text.selectedRange];
    return true;
}
bool axio_jump_line(void *view,size_t line) {
    return axio_jump_to(view,line,1);
}
void axio_text_forget(void *view,const char *key) {
    [textView(view) forget:@(key)];
}
void axio_text_rename(void *view,const char *key,const char *next) {
    [textView(view) rename:@(key) to:@(next)];
}
static void sizeRuler(AxioTextView *text) {
    CGFloat width=text.reviewMarks || text.lineStarts.length/sizeof(NSUInteger)>9999 ? 56 : 36;
    text.enclosingScrollView.verticalRulerView.ruleThickness=ceil(width*text.textScale);
}

static void applyFont(AxioTextView *text) {
    CGFloat scale=text.textScale;
    text.font=text.field?[NSFont systemFontOfSize:13*scale]:
        text.draft?[NSFont systemFontOfSize:15*scale]:
        [NSFont monospacedSystemFontOfSize:14*scale weight:NSFontWeightRegular];
    if (text.field) text.textContainerInset=NSMakeSize(4,MAX(1,floor((32-ceil(text.font.ascender-text.font.descender))/2)));
}

void axio_text_scale(void *view,double scale) {
    AxioTextView *text=textView(view);
    if (text.textScale==scale) return;
    AxioReadingPosition at=readingPosition(text);
    text.textScale=scale;
    applyFont(text);
    if (text.enclosingScrollView.rulersVisible) sizeRuler(text);
    restoreReadingPosition(text,at);
}

void axio_text_set(void *view,const char *s,size_t length,int mode,size_t cursor,const char *key) {
    AxioTextView *text=textView(view);
    [text setAside];
    text.agent=mode==3;
    text.field=mode>=4 && mode!=9 && mode!=33;
    text.textContainerInset=text.field?NSMakeSize(4,7):NSMakeSize(11,12);
    text.draft=mode==0||mode==33||text.agent||text.field;
    text.editable=mode!=2 && mode!=9;
    [text updateDragTypeRegistration];
    text.accessibilityLabel=mode==35?@"Search choices for this set-up":mode==34?@"What new worktrees get":mode==33?@"Pull request text":mode==32?@"Pull request title":mode==31?@"Dictation words":mode==30?@"Commit title, date or ID":mode==29?@"Terminal name":mode==28?@"Commit message":mode==27?@"New branch name":mode==26?@"Local branch":mode==25?@"Note for the agent":mode==24?@"Branch, folder or commit":mode==23?@"Search symbols in this file":mode==22?@"Search choices for this chat":mode==21?@"New path for this file":mode==20?@"New folder path":mode==19?@"Search queued follow-ups":mode==18?@"Search keyboard shortcuts":mode==17?@"Line and optional column":mode==16?@"Search changed lines":mode==15?@"Search settings":mode==14?@"New file path":mode==12?@"Find text in project":mode==11?@"Replace with":mode==10?@"Search agent activity":mode==9?@"Terminal output":mode==7?@"File name or path, optional line and column":mode==8?@"Search commands":mode==6?@"Find":mode==4?@"Search chats":mode==5?@"Chat name":text.agent?@"Agent prompt":mode==0?@"Draft":(mode==1?@"File editor":@"Review edits");
    NSColor *bg=text.draft?[NSColor colorWithSRGBRed:27/255. green:29/255. blue:35/255. alpha:1]:
        [NSColor colorWithSRGBRed:18/255. green:20/255. blue:26/255. alpha:1];
    text.backgroundColor=bg;
    text.enclosingScrollView.backgroundColor=bg;
    text.repaired=nil;
    text.string=axioBufferText(s,length);
    applyFont(text);
    text.textColor=[NSColor colorWithSRGBRed:.88 green:.90 blue:.95 alpha:1];
    // Replacing the string keeps the first character's attributes, so a
    // review that opens with a changed line would tint everything after it.
    [text.textStorage removeAttribute:NSBackgroundColorAttributeName range:NSMakeRange(0,text.textStorage.length)];
    NSMutableDictionary *typing=[text.typingAttributes mutableCopy];
    [typing removeObjectForKey:NSBackgroundColorAttributeName];
    text.typingAttributes=typing;
    NSScrollView *pane=text.enclosingScrollView;
    if (mode==1 || mode==2) {
        if (!pane.hasVerticalRuler) {
            pane.verticalRulerView=[[AxioLines alloc] initWithScrollView:pane orientation:NSVerticalRuler];
            pane.hasVerticalRuler=YES;
            pane.verticalRulerView.clientView=text;
        }
        sizeRuler(text);
        [pane.verticalRulerView setNeedsDisplay:YES];
    }
    pane.rulersVisible=mode==1;
    text.selectedRange=NSMakeRange(MIN(cursor,text.string.length),0);
    [text scrollRangeToVisible:text.selectedRange];
    [text resume:@(key)];
    [text setNeedsDisplay:YES];
}

void axio_review_lines(void *view, const uint8_t *marks, size_t count) {
    AxioTextView *text=textView(view);
    text.reviewMarks=[NSData dataWithBytes:marks length:count];
    NSString *source=text.string;
    [text.textStorage beginEditing];
    __block NSUInteger row=0;
    [source enumerateSubstringsInRange:NSMakeRange(0,source.length)
      options:NSStringEnumerationByLines|NSStringEnumerationSubstringNotRequired
      usingBlock:^(NSString *line,NSRange range,NSRange whole,BOOL *stop) {
        if (row>=count) { *stop=YES; return; }
        uint8_t tag=marks[row++]&0x7f;
        if (tag!='+' && tag!='-') return;
        NSColor *ink=reviewInk(tag);
        [text.textStorage addAttribute:NSForegroundColorAttributeName value:ink range:range];
        [text.textStorage addAttribute:NSBackgroundColorAttributeName value:[ink colorWithAlphaComponent:.11] range:range];
    }];
    [text.textStorage endEditing];
    sizeRuler(text);
    text.enclosingScrollView.rulersVisible=YES;
    [text.enclosingScrollView.verticalRulerView setNeedsDisplay:YES];
}

// Separate adjacent words at a caret, without changing literal selection replacements.
void axio_select_output(void *view) {
    AxioTextView *text=textView(view);
    if (!text.editable) text.selectedRange=NSMakeRange(0,text.string.length);
}
void axio_focus_query(void *view) {
    AxioTextView *text=textView(view);
    if (!text.field) return;
    axio_text_focus(view);
    // GPUI may attach the field just after this frame callback.
    if (!text.hasMarkedText) text.selectedRange=NSMakeRange(0,text.string.length);
}

typedef struct { size_t start, length; uint8_t ink; } AxioColorRun;

void axio_highlight(void *view, const AxioColorRun *runs, size_t count) {
    AxioTextView *text=textView(view);
    if (text.hasMarkedText) return;
    NSLayoutManager *layout=text.layoutManager;
    NSUInteger length=text.string.length;
    [layout removeTemporaryAttribute:NSForegroundColorAttributeName forCharacterRange:NSMakeRange(0,length)];
    if (!count) return;
    NSColor *colors[]={
        [NSColor colorWithSRGBRed:.60 green:.76 blue:1 alpha:1],
        [NSColor colorWithSRGBRed:.58 green:.86 blue:.69 alpha:1],
        [NSColor colorWithSRGBRed:.62 green:.66 blue:.72 alpha:1],
        [NSColor colorWithSRGBRed:1 green:.78 blue:.52 alpha:1]
    };
    for (size_t i=0;i<count;i++) {
        AxioColorRun r=runs[i];
        if (r.start>length || r.length>length-r.start || r.ink<1 || r.ink>4) return;
        [layout addTemporaryAttribute:NSForegroundColorAttributeName value:colors[r.ink-1]
            forCharacterRange:NSMakeRange(r.start,r.length)];
    }
}

void axio_wrap(void *view, bool wrap) {
    AxioTextView *text=textView(view);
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
