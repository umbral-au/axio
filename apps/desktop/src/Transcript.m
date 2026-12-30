#import "TextScale.h"

extern void axio_transcript_position(void *context, bool above);
extern void axio_transcript_link(void *context, const char *href);

// Marks the characters of one block that has a filled shape behind it. The
// value is unique to the block, so neighbouring blocks stay separate.
static NSString *const AxioShape=@"AxioShape";

static const CGFloat kColumn=736;
static const CGFloat kPad=12;

// Draws the rounded fills behind prompts and code, the bar beside a quote
// and the line of a rule, none of which a text attribute can express.
@interface AxioLayout : NSLayoutManager
@end
@implementation AxioLayout
- (void)drawBackgroundForGlyphRange:(NSRange)glyphs atPoint:(NSPoint)origin {
    [super drawBackgroundForGlyphRange:glyphs atPoint:origin];
    NSTextStorage *storage=self.textStorage;
    NSTextContainer *container=self.textContainers.firstObject;
    NSRange shown=[self characterRangeForGlyphRange:glyphs actualGlyphRange:NULL];
    NSUInteger at=shown.location;
    while (at<NSMaxRange(shown)) {
        NSRange whole;
        NSDictionary *shape=[storage attribute:AxioShape atIndex:at
            longestEffectiveRange:&whole inRange:NSMakeRange(0,storage.length)];
        at=NSMaxRange(whole);
        if (!shape) continue;
        NSRange range=[self glyphRangeForCharacterRange:whole actualCharacterRange:NULL];
        __block NSRect used=NSZeroRect;
        [self enumerateLineFragmentsForGlyphRange:range usingBlock:^(NSRect rect,NSRect usedRect,
            NSTextContainer *c,NSRange r,BOOL *stop) {
            used=NSIsEmptyRect(used)?usedRect:NSUnionRect(used,usedRect);
        }];
        NSParagraphStyle *style=[storage attribute:NSParagraphStyleAttributeName
            atIndex:whole.location effectiveRange:NULL];
        CGFloat left=style.headIndent-kPad;
        CGFloat right=container.size.width+style.tailIndent+kPad;
        NSRect box=NSMakeRect(origin.x+left,origin.y+NSMinY(used)-8,right-left,NSHeight(used)+16);
        [(NSColor *)shape[@"color"] setFill];
        NSString *kind=shape[@"kind"];
        if ([kind isEqualToString:@"bar"]) {
            box=NSMakeRect(origin.x+left,origin.y+NSMinY(used),3,NSHeight(used));
            [[NSBezierPath bezierPathWithRoundedRect:box xRadius:1.5 yRadius:1.5] fill];
        } else if ([kind isEqualToString:@"rule"]) {
            NSRectFill(NSMakeRect(origin.x+left+kPad,origin.y+NSMidY(used),right-left-2*kPad,1));
        } else {
            CGFloat radius=[shape[@"radius"] doubleValue];
            [[NSBezierPath bezierPathWithRoundedRect:box xRadius:radius yRadius:radius] fill];
        }
    }
}
@end

@interface AxioTranscript : NSTextView <NSTextViewDelegate>
@property(nonatomic) void *context;
@property(nonatomic) NSDictionary<NSString *, NSColor *> *palette;
@property(nonatomic) CGFloat textScale;
@property(nonatomic) BOOL follow;
@property(nonatomic) uint64_t sent;
@property(nonatomic) BOOL searching;
@property(nonatomic) BOOL hold;
@property(nonatomic) BOOL pressed;
@property(nonatomic,copy) NSString *copied;
@property(nonatomic,copy) NSString *elapsed;
@property(nonatomic) BOOL thinking;
@property(nonatomic) BOOL updating;
@property(nonatomic) uint64_t selectionStamp;
@end

@implementation AxioTranscript {
    NSString *_key;
    NSMutableArray<NSString *> *_lines;
    NSMutableArray<NSNumber *> *_starts;
    NSMutableArray<NSNumber *> *_turns;
    // The turn whose question was just sent, or 0, and the least height that
    // lets it stand at the top.
    uint64_t _question;
    CGFloat _room;
    NSUInteger _shapes;
    NSRange _clock;
    NSRange _pause;
    BOOL _resume;
    CGFloat _pausedTop;
}
// AppKit tracks a drag inside mouseDown, before there is a selected range.
- (void)mouseDown:(NSEvent *)event {
    _pressed=YES;
    @try { [super mouseDown:event]; }
    @finally { self.pressed=NO; }
}
- (void)setPressed:(BOOL)pressed {
    _pressed=pressed;
    if (!pressed) [self positionChanged:nil];
}
- (void)textViewDidChangeSelection:(NSNotification *)notification {
    if (!_updating) _selectionStamp++;
}
- (BOOL)selecting {
    return _pressed || self.selectedRange.length;
}
// Paint the confirmation on the link. Replacing the word in storage
// would change the positions of selected text and search matches.
- (NSRange)copiedRange {
    __block NSRange mark=NSMakeRange(NSNotFound,0);
    if (!_copied) return mark;
    [self.textStorage enumerateAttribute:NSLinkAttributeName inRange:NSMakeRange(0,self.string.length)
        options:0 usingBlock:^(id link,NSRange range,BOOL *stop) {
            if ([link isEqual:self.copied]) {
                mark=range;
                *stop=YES;
            }
        }];
    return mark;
}
- (NSRect)liveRect:(NSRange)range {
    if (!range.length) return NSZeroRect;
    NSLayoutManager *layout=self.layoutManager;
    NSRange glyphs=[layout glyphRangeForCharacterRange:range actualCharacterRange:NULL];
    NSRect box=[layout boundingRectForGlyphRange:glyphs inTextContainer:self.textContainer];
    return NSOffsetRect(box,self.textContainerOrigin.x,self.textContainerOrigin.y);
}
- (NSRect)clockRect {
    return [self liveRect:_clock];
}
- (NSRect)pauseRect {
    NSRect box=[self liveRect:_pause];
    if (!NSIsEmptyRect(box)) box.size.width=MAX(box.size.width,64*_textScale);
    return box;
}
- (void)drawLive:(NSString *)words in:(NSRect)box dirty:(NSRect)dirty {
    if (!NSIntersectsRect(dirty,box)) return;
    NSFont *font=[NSFont monospacedDigitSystemFontOfSize:12*_textScale weight:NSFontWeightRegular];
    NSDictionary *style=@{NSFontAttributeName:font,NSForegroundColorAttributeName:_palette[@"muted"]};
    CGFloat height=[words sizeWithAttributes:style].height;
    [words drawAtPoint:NSMakePoint(NSMinX(box),NSMidY(box)-height/2) withAttributes:style];
}
- (void)drawRect:(NSRect)dirty {
    [super drawRect:dirty];
    if (_elapsed) [self drawLive:_elapsed in:[self clockRect] dirty:dirty];
    if (_thinking) [self drawLive:@"Thinking" in:[self pauseRect] dirty:dirty];
    NSRange mark=[self copiedRange];
    if (!mark.length) return;
    NSLayoutManager *layout=self.layoutManager;
    NSRange glyphs=[layout glyphRangeForCharacterRange:mark actualCharacterRange:NULL];
    NSRect box=[layout boundingRectForGlyphRange:glyphs inTextContainer:self.textContainer];
    box=NSOffsetRect(box,self.textContainerOrigin.x,self.textContainerOrigin.y);
    if (!NSIntersectsRect(dirty,box)) return;
    NSDictionary *attributes=[self.textStorage attributesAtIndex:mark.location effectiveRange:NULL];
    NSColor *fill=attributes[AxioShape][@"color"]?:_palette[@"panel"];
    if (NSIntersectionRange(mark,self.selectedRange).length) fill=_palette[@"selection"];
    [fill setFill];
    NSRectFill(box);
    NSFont *font=attributes[NSFontAttributeName];
    NSDictionary *style=@{NSFontAttributeName:font,NSForegroundColorAttributeName:_palette[@"success"]};
    NSSize size=[@"Copied" sizeWithAttributes:style];
    // The next action is separated by three spaces.
    [NSGraphicsContext saveGraphicsState];
    NSAffineTransform *place=NSAffineTransform.transform;
    [place translateXBy:NSMinX(box) yBy:NSMidY(box)-size.height/2];
    [place scaleXBy:MIN(1,(box.size.width+6*_textScale)/size.width) yBy:1];
    [place concat];
    [@"Copied" drawAtPoint:NSZeroPoint withAttributes:style];
    [NSGraphicsContext restoreGraphicsState];
}
// Keep the text in a readable column, centred in a wide pane.
- (void)setFrameSize:(NSSize)size {
    [super setFrameSize:size];
    CGFloat side=MAX(20,floor((size.width-kColumn)/2));
    if (self.textContainerInset.width!=side) self.textContainerInset=NSMakeSize(side,18);
}
// A pane beside the chat makes its lines wrap, and a longer prompt takes
// height from it. Neither is somebody scrolling up to read.
- (void)resizeWithOldSuperviewSize:(NSSize)old {
    CGFloat top=NSMinY(self.enclosingScrollView.contentView.bounds);
    BOOL follow=!_searching && ![self selecting] && top+old.height>=NSHeight(self.frame)-0.5;
    CGFloat width=NSWidth(self.frame);
    AxioReadingPosition at=readingPosition(self);
    [super resizeWithOldSuperviewSize:old];
    if (follow) {
        [self latest];
        return;
    }
    if (_question) [self fit];
    if (NSWidth(self.frame)!=width) restoreReadingPosition(self,at);
    else if (_question) [self scrollPoint:NSMakePoint(0,top)];
}
- (BOOL)textView:(NSTextView *)view clickedOnLink:(id)link atIndex:(NSUInteger)index {
    if (_context && [link isKindOfClass:NSString.class]) axio_transcript_link(_context,[link UTF8String]);
    // Handled here, so AppKit never opens an address by itself.
    return YES;
}

- (NSFont *)font:(CGFloat)size bold:(BOOL)bold italic:(BOOL)italic code:(BOOL)code {
    NSFont *font=code?[NSFont monospacedSystemFontOfSize:(size-1)*_textScale weight:bold?NSFontWeightSemibold:NSFontWeightRegular]
        :[NSFont systemFontOfSize:size*_textScale weight:bold?NSFontWeightSemibold:NSFontWeightRegular];
    if (italic) {
        NSFontDescriptor *slanted=[font.fontDescriptor fontDescriptorWithSymbolicTraits:
            font.fontDescriptor.symbolicTraits|NSFontDescriptorTraitItalic];
        font=[NSFont fontWithDescriptor:slanted size:font.pointSize]?:font;
    }
    return font;
}
- (NSDictionary *)shape:(NSString *)kind color:(NSString *)color radius:(CGFloat)radius {
    return @{@"id":@(++_shapes),@"kind":kind,@"color":_palette[color],@"radius":@(radius)};
}
- (void)add:(NSString *)text to:(NSMutableAttributedString *)out with:(NSDictionary *)attributes {
    [out appendAttributedString:[[NSAttributedString alloc] initWithString:text attributes:attributes]];
}

// One block of the conversation as text that ends its own paragraph.
- (NSAttributedString *)build:(NSDictionary *)block {
    NSString *kind=block[@"k"];
    NSInteger level=[block[@"n"] integerValue];
    BOOL quoted=[block[@"q"] boolValue];
    BOOL code=[kind isEqualToString:@"code"]||[kind isEqualToString:@"table"];
    BOOL prompt=[kind isEqualToString:@"prompt"];
    BOOL heading=[kind isEqualToString:@"h"];
    BOOL label=[kind isEqualToString:@"label"];
    NSMutableParagraphStyle *style=[[NSMutableParagraphStyle alloc] init];
    CGFloat indent=quoted?16:0;
    CGFloat size=14;
    style.lineSpacing=5;
    style.paragraphSpacing=11;
    NSMutableDictionary *base=[NSMutableDictionary dictionary];
    base[NSForegroundColorAttributeName]=_palette[quoted?@"secondary":@"text"];
    if (heading) {
        size=level<=1?20:level==2?17:15;
        style.paragraphSpacingBefore=level<=2?10:6;
        style.paragraphSpacing=8;
    } else if ([kind isEqualToString:@"item"]) {
        indent+=level*20;
        style.tabStops=@[[[NSTextTab alloc] initWithTextAlignment:NSTextAlignmentLeft location:indent+22 options:@{}]];
        style.firstLineHeadIndent=indent;
        indent+=22;
        style.paragraphSpacing=5;
    } else if (code) {
        indent+=kPad;
        style.tailIndent=-kPad;
        style.lineSpacing=3;
        style.paragraphSpacing=0;
        base[AxioShape]=[self shape:@"fill" color:@"code" radius:8];
    } else if (prompt) {
        indent=64+kPad;
        style.tailIndent=-kPad;
        style.paragraphSpacing=0;
        base[AxioShape]=[self shape:@"fill" color:@"prompt" radius:13];
    } else if ([kind isEqualToString:@"head"]) {
        style.paragraphSpacing=7;
        style.paragraphSpacingBefore=8;
    } else if (label) {
        size=12;
        base[NSForegroundColorAttributeName]=_palette[@"muted"];
    } else if ([kind isEqualToString:@"rule"]) {
        base[AxioShape]=[self shape:@"rule" color:@"rule" radius:0];
    }
    if (quoted && !code) base[AxioShape]=[self shape:@"bar" color:@"rule" radius:0];
    if (![kind isEqualToString:@"item"]) style.firstLineHeadIndent=indent;
    style.headIndent=indent;
    base[NSParagraphStyleAttributeName]=style;
    base[NSFontAttributeName]=[self font:size bold:heading italic:NO code:code];

    NSMutableAttributedString *out=[[NSMutableAttributedString alloc] init];
    NSDictionary *small=({
        NSMutableDictionary *d=[base mutableCopy];
        d[NSFontAttributeName]=[NSFont systemFontOfSize:11.5*_textScale weight:NSFontWeightMedium];
        d[NSForegroundColorAttributeName]=_palette[@"muted"];
        d;
    });
    // Space around a filled block sits outside its fill, on lines of its own.
    NSDictionary *(^gap)(CGFloat)=^(CGFloat height) {
        NSMutableParagraphStyle *line=[[NSMutableParagraphStyle alloc] init];
        line.minimumLineHeight=line.maximumLineHeight=height;
        return @{NSParagraphStyleAttributeName:line,NSFontAttributeName:[NSFont systemFontOfSize:4]};
    };
    if (code||prompt) [self add:@"\n" to:out with:gap(8)];
    if (prompt) [self add:@"You\n" to:out with:small];
    NSString *action=[block[@"a"] isKindOfClass:NSString.class]?block[@"a"]:nil;
    if ([kind isEqualToString:@"code"]) {
        NSString *language=[block[@"l"] length]?block[@"l"]:@"Code";
        [self add:language to:out with:small];
        if (action) {
            NSMutableDictionary *copy=[small mutableCopy];
            copy[NSLinkAttributeName]=action;
            [self add:@"   " to:out with:small];
            [self add:@"Copy" to:out with:copy];
        }
        [self add:@"\n" to:out with:small];
    }
    if ([kind isEqualToString:@"item"] && [block[@"l"] length]) {
        NSMutableDictionary *marker=[base mutableCopy];
        marker[NSForegroundColorAttributeName]=_palette[@"muted"];
        [self add:[block[@"l"] stringByAppendingString:@"\t"] to:out with:marker];
    }
    for (NSArray *run in block[@"r"]) {
        NSInteger bits=[run[1] integerValue];
        if (bits&128) {
            NSRange range=NSMakeRange(self.textStorage.length+out.length,[run[0] length]);
            if (label) _pause=range;
            else _clock=range;
        }
        NSString *href=[run[2] isKindOfClass:NSString.class]?run[2]:nil;
        NSMutableDictionary *attributes=[base mutableCopy];
        if (prompt) attributes[@"AxioQuestion"]=@YES;
        if (!label && ![kind isEqualToString:@"head"] && ![kind isEqualToString:@"rule"])
            attributes[@"AxioMessage"]=@YES;
        BOOL inlineCode=(bits&4) && !code;
        attributes[NSFontAttributeName]=[self font:size bold:heading||(bits&1) italic:(bits&2)!=0 code:code||inlineCode];
        if (inlineCode) attributes[NSBackgroundColorAttributeName]=_palette[@"code"];
        if (bits&8) attributes[NSStrikethroughStyleAttributeName]=@(NSUnderlineStyleSingle);
        if (bits&16) attributes[NSForegroundColorAttributeName]=_palette[@"muted"];
        if (bits&32) attributes[NSForegroundColorAttributeName]=_palette[@"success"];
        if (bits&64) attributes[NSForegroundColorAttributeName]=_palette[@"warning"];
        if (href) {
            attributes[NSLinkAttributeName]=href;
            // An address from the reply is underlined. An action of the app is not.
            if (![href hasPrefix:@"axio:"]) attributes[NSUnderlineStyleAttributeName]=@(NSUnderlineStyleSingle);
        }
        [self add:run[0] to:out with:attributes];
    }
    if ([kind isEqualToString:@"rule"]) [self add:@"\u00a0" to:out with:base];
    [self add:@"\n" to:out with:base];
    if (code||prompt) [self add:@"\n" to:out with:gap(prompt?20:14)];
    return out;
}

- (BOOL)atEnd {
    NSClipView *clip=self.enclosingScrollView.contentView;
    return NSMaxY(clip.bounds)>=NSHeight(self.frame)-0.5;
}
- (void)positionChanged:(NSNotification *)note {
    if (_context && !_pressed && !_updating) axio_transcript_position(_context, ![self atEnd]);
}
- (BOOL)following {
    BOOL pausedHere=_resume && _pausedTop==NSMinY(self.enclosingScrollView.contentView.bounds);
    return _follow || (!_searching && ![self selecting] && (pausedHere || [self atEnd]));
}
// Room below the question just sent, so that it can stand at the top. This is
// scroll extent, never characters that could be found or copied. Lines wrap
// again and the view changes its height, so no earlier result is kept.
- (void)fit {
    NSLayoutManager *layout=self.layoutManager;
    [layout ensureLayoutForTextContainer:self.textContainer];
    // AppKit can come here in the middle of a change, before a turn is in the text.
    NSUInteger at=_question?[_turns indexOfObject:@(_question)]:NSNotFound;
    if (at!=NSNotFound) {
        NSUInteger glyph=[layout glyphIndexForCharacterAtIndex:_starts[at].unsignedIntegerValue];
        NSRect row=[layout lineFragmentRectForGlyphAtIndex:glyph effectiveRange:NULL];
        // The line before “You” is as tall as the fill's top padding.
        CGFloat top=NSMinY(row)+self.textContainerOrigin.y-round(12*_textScale);
        _room=MAX(0,top)+NSHeight(self.enclosingScrollView.contentView.bounds);
        self.minSize=NSMakeSize(0,_room);
    }
    [self sizeToFit];
}
// AppKit asks for the height of the clip view each time that changes, after
// the text view was resized.
- (void)setMinSize:(NSSize)size {
    [super setMinSize:NSMakeSize(size.width,MAX(size.height,_room))];
}
- (void)forgetQuestion {
    _question=0;
    _room=0;
    self.minSize=NSZeroSize;
}
- (void)latest {
    [self fit];
    [self scrollPoint:NSMakePoint(0,MAX(0,NSHeight(self.frame)-NSHeight(self.enclosingScrollView.contentView.bounds)))];
}
// Replace the conversation from the first block that changed. Text above
// it is untouched, so a reply can grow without moving what is being read
// or losing a selection there.
- (void)show:(NSArray<NSString *> *)lines key:(NSString *)key {
    BOOL reset=![key isEqualToString:_key];
    if (reset) {
        _key=[key copy];
        _lines=[NSMutableArray array];
        _starts=[NSMutableArray array];
        _turns=[NSMutableArray array];
    }
    NSUInteger same=0;
    while (same<_lines.count && same<lines.count && [_lines[same] isEqualToString:lines[same]]) same++;
    if (!reset && same==_lines.count && same==lines.count) return;
    // Frame changes during layout are not scrolls. Publish only the final edge.
    _updating=YES;
    if (reset) [self forgetQuestion];
    BOOL hold=_hold && !reset;
    _hold=NO;
    BOOL follow=!hold && (reset || [self following]);
    NSPoint origin=self.enclosingScrollView.contentView.bounds.origin;
    BOOL selecting=!reset && [self selecting];
    _resume=selecting && !hold && !_searching &&
        ([self atEnd] || (_resume && origin.y==_pausedTop));
    _pausedTop=origin.y;
    NSRange selected=self.selectedRange;
    NSString *match=selecting && selected.length ? [self.string substringWithRange:selected] : nil;
    if (_sent && !reset && follow) _question=_sent;
    _sent=0;
    _follow=NO;
    NSTextStorage *storage=self.textStorage;
    NSUInteger start=same<_starts.count?_starts[same].unsignedIntegerValue:storage.length;
    if (reset) start=0;
    if (start<NSMaxRange(_clock)) _clock=NSMakeRange(0,0);
    if (start<NSMaxRange(_pause)) _pause=NSMakeRange(0,0);
    NSString *was=[storage.string substringFromIndex:start];
    [storage beginEditing];
    [storage deleteCharactersInRange:NSMakeRange(start,storage.length-start)];
    [_lines removeObjectsInRange:NSMakeRange(same,_lines.count-same)];
    [_starts removeObjectsInRange:NSMakeRange(same,_starts.count-same)];
    [_turns removeObjectsInRange:NSMakeRange(same,_turns.count-same)];
    for (NSUInteger i=same;i<lines.count;i++) {
        NSDictionary *block=[NSJSONSerialization JSONObjectWithData:
            [lines[i] dataUsingEncoding:NSUTF8StringEncoding] options:0 error:NULL];
        [_starts addObject:@(storage.length)];
        [_lines addObject:lines[i]];
        BOOL read=[block isKindOfClass:NSDictionary.class];
        [_turns addObject:read?@([block[@"t"] unsignedLongLongValue]):@0];
        if (read) [storage appendAttributedString:[self build:block]];
    }
    [storage endEditing];
    if (reset) self.selectedRange=NSMakeRange(0,0);
    // Messages can come above it and old turns go, itself included.
    if (_question && ![_turns containsObject:@(_question)]) [self forgetQuestion];
    if (hold) {
        if (NSMaxRange(selected)<=storage.length) self.selectedRange=selected;
        [self fit];
        [self scrollPoint:origin];
    } else if (!follow && (_searching || selecting)) {
        if (NSMaxRange(selected)<=storage.length && (!match ||
            [match isEqualToString:[storage.string substringWithRange:selected]])) self.selectedRange=selected;
        [self fit];
        [self scrollPoint:origin];
    } else if (follow) {
        [self latest];
        // The end takes over once new words need more than that room.
        if (NSHeight(self.frame)>_room && ![[storage.string substringFromIndex:start] isEqualToString:was])
            [self forgetQuestion];
    }
    _updating=NO;
    [self positionChanged:nil];
}

// Both Tab and Find use this path. The lower strip masks the last
// 32 points without changing the document or its scroll limit.
- (void)scrollRangeToVisible:(NSRange)range {
    [super scrollRangeToVisible:range];
    if (!range.length || [self atEnd]) return;
    NSLayoutManager *layout=self.layoutManager;
    NSRange glyphs=[layout glyphRangeForCharacterRange:range actualCharacterRange:NULL];
    NSRect hit=[layout boundingRectForGlyphRange:glyphs inTextContainer:self.textContainer];
    NSRect visible=self.enclosingScrollView.contentView.bounds;
    CGFloat bottom=NSMaxY(hit)+self.textContainerOrigin.y+32;
    if (NSHeight(hit)+32<=NSHeight(visible) && bottom>NSMaxY(visible))
        [self scrollPoint:NSMakePoint(NSMinX(visible),ceil(bottom-NSHeight(visible)))];
}

// Tab walks the links of a focused conversation, as it would on a page.
- (BOOL)step:(BOOL)forward {
    NSTextStorage *storage=self.textStorage;
    NSRange selected=self.selectedRange;
    NSRange search=forward?NSMakeRange(NSMaxRange(selected),storage.length-NSMaxRange(selected))
        :NSMakeRange(0,selected.location);
    __block NSRange found=NSMakeRange(NSNotFound,0);
    [storage enumerateAttribute:NSLinkAttributeName inRange:search
        options:forward?0:NSAttributedStringEnumerationReverse
        usingBlock:^(id value,NSRange range,BOOL *stop) {
            if (value) {
                found=range;
                *stop=YES;
            }
        }];
    if (found.location==NSNotFound) return NO;
    self.selectedRange=found;
    [self scrollRangeToVisible:found];
    return YES;
}
- (id)selectedLink {
    NSRange selected=self.selectedRange;
    if (!selected.length) return nil;
    NSRange whole;
    id link=[self.textStorage attribute:NSLinkAttributeName atIndex:selected.location
        longestEffectiveRange:&whole inRange:NSMakeRange(0,self.textStorage.length)];
    return NSEqualRanges(whole,selected)?link:nil;
}
- (BOOL)activate {
    id link=self.selectedLink;
    return link && [self textView:self clickedOnLink:link atIndex:self.selectedRange.location];
}
- (void)leaveLink {
    if (self.selectedLink) self.selectedRange=NSMakeRange(self.selectedRange.location,0);
}
@end

static AxioTranscript *transcript(void *view) {
    return (AxioTranscript *)((__bridge NSScrollView *)view).documentView;
}

static NSColor *rgba(NSNumber *value) {
    unsigned long v=value.unsignedLongValue;
    return [NSColor colorWithSRGBRed:((v>>24)&255)/255. green:((v>>16)&255)/255.
        blue:((v>>8)&255)/255. alpha:(v&255)/255.];
}

// `palette` is a JSON object of colour roles as 0xRRGGBBAA numbers.
void *axio_transcript_create(void *context,const char *palette) {
    NSScrollView *scroll=[[NSScrollView alloc] initWithFrame:NSMakeRect(0,0,600,400)];
    scroll.hasVerticalScroller=YES;
    scroll.autohidesScrollers=YES;
    scroll.appearance=[NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    scroll.borderType=NSNoBorder;
    NSTextStorage *storage=[[NSTextStorage alloc] init];
    AxioLayout *layout=[[AxioLayout alloc] init];
    [storage addLayoutManager:layout];
    NSTextContainer *container=[[NSTextContainer alloc] initWithSize:NSMakeSize(scroll.contentSize.width,CGFLOAT_MAX)];
    container.widthTracksTextView=YES;
    [layout addTextContainer:container];
    AxioTranscript *text=[[AxioTranscript alloc] initWithFrame:scroll.contentView.bounds textContainer:container];
    NSDictionary *numbers=[NSJSONSerialization JSONObjectWithData:
        [NSData dataWithBytes:palette length:strlen(palette)] options:0 error:NULL];
    NSMutableDictionary *colors=[NSMutableDictionary dictionary];
    for (NSString *role in numbers) colors[role]=rgba(numbers[role]);
    text.textScale=1;
    text.palette=colors;
    text.context=context;
    text.delegate=text;
    text.editable=NO;
    text.selectable=YES;
    text.richText=YES;
    text.importsGraphics=NO;
    text.automaticLinkDetectionEnabled=NO;
    text.automaticDataDetectionEnabled=NO;
    text.displaysLinkToolTips=NO;
    [text forgetQuestion];
    text.maxSize=NSMakeSize(CGFLOAT_MAX,CGFLOAT_MAX);
    text.verticallyResizable=YES;
    text.horizontallyResizable=NO;
    text.autoresizingMask=NSViewWidthSizable;
    text.backgroundColor=colors[@"panel"];
    scroll.backgroundColor=colors[@"panel"];
    text.linkTextAttributes=@{NSForegroundColorAttributeName:colors[@"link"],
        NSCursorAttributeName:NSCursor.pointingHandCursor};
    text.selectedTextAttributes=@{NSBackgroundColorAttributeName:colors[@"selection"]};
    text.accessibilityLabel=@"Conversation";
    scroll.documentView=text;
    scroll.contentView.postsBoundsChangedNotifications=YES;
    [NSNotificationCenter.defaultCenter addObserver:text selector:@selector(positionChanged:)
        name:NSViewBoundsDidChangeNotification object:scroll.contentView];
    // Growing to fit, zooming or shrinking around a selection can change
    // the distance to the end without moving the clip view's origin.
    for (NSView *view in @[scroll.contentView,text]) {
        view.postsFrameChangedNotifications=YES;
        [NSNotificationCenter.defaultCenter addObserver:text selector:@selector(positionChanged:)
            name:NSViewFrameDidChangeNotification object:view];
    }
    return (__bridge_retained void *)scroll;
}
// Neither the clock nor the pause edits the text storage or announces a word.
void axio_transcript_time(void *view,const char *time,bool thinking) {
    AxioTranscript *text=transcript(view);
    if (text.thinking!=thinking) {
        text.thinking=thinking;
        [text setNeedsDisplayInRect:[text pauseRect]];
    }
    NSString *next=time?@(time):nil;
    if (text.elapsed==next || [text.elapsed isEqual:next]) return;
    text.elapsed=next;
    [text setNeedsDisplayInRect:[text clockRect]];
}
void axio_transcript_copied(void *view,const char *href) {
    AxioTranscript *text=transcript(view);
    NSString *next=href?@(href):nil;
    if (text.copied==next || [text.copied isEqual:next]) return;
    text.copied=next;
    text.needsDisplay=YES;
}
void axio_transcript_scale(void *view,double scale) {
    AxioTranscript *text=transcript(view);
    if (scale==text.textScale) return;
    text.updating=YES;
    CGFloat ratio=scale/text.textScale;
    BOOL follow=!text.searching && ![text selecting] && [text atEnd];
    AxioReadingPosition at=readingPosition(text);
    text.textScale=scale;
    // Restyle the live runs in place. Rebuilding the conversation would
    // discard a selection, the link under it and pending Find matches.
    NSTextStorage *storage=text.textStorage;
    [storage beginEditing];
    [storage enumerateAttribute:NSFontAttributeName inRange:NSMakeRange(0,storage.length)
        options:0 usingBlock:^(NSFont *font,NSRange range,BOOL *stop) {
            if (!font || font.pointSize==4) return;
            NSFont *sized=[NSFont fontWithDescriptor:font.fontDescriptor size:font.pointSize*ratio];
            if (sized) [storage addAttribute:NSFontAttributeName value:sized range:range];
        }];
    [storage endEditing];
    if (follow) [text latest];
    else {
        [text fit];
        restoreReadingPosition(text,at);
    }
    text.updating=NO;
    [text positionChanged:nil];
}

bool axio_transcript_reading(void *view, size_t *at, double *clipped, size_t *start, size_t *end) {
    AxioTranscript *text=transcript(view);
    NSRange selection=text.selectedRange;
    if (!text.string.length || [text following] || (!selection.length && (text.pressed || [text atEnd]))) return false;
    AxioReadingPosition row=readingPosition(text);
    *at=row.character;
    *clipped=row.offset;
    *start=selection.location;
    *end=NSMaxRange(selection);
    return true;
}
const char *axio_transcript_text(void *view, size_t *length) {
    NSString *value=transcript(view).string;
    *length=[value lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    return value.UTF8String;
}
void axio_transcript_restore(void *view, size_t at, double clipped, size_t start, size_t end) {
    AxioTranscript *text=transcript(view);
    if (end<start || end>text.string.length) return;
    // Restoring the reader's old words is not a new choice.
    text.updating=YES;
    text.selectedRange=NSMakeRange(start,end-start);
    text.updating=NO;
    if (at<text.string.length) restoreReadingPosition(text,(AxioReadingPosition){at,clipped});
}

void axio_transcript_release(void *view) {
    [NSNotificationCenter.defaultCenter removeObserver:transcript(view)
        name:NSViewBoundsDidChangeNotification object:((__bridge NSScrollView *)view).contentView];
    AxioTranscript *text=transcript(view);
    for (NSView *observed in @[((__bridge NSScrollView *)view).contentView,text])
        [NSNotificationCenter.defaultCenter removeObserver:text
            name:NSViewFrameDidChangeNotification object:observed];
    text.context=NULL;
    CFRelease(view);
}
// `lines` holds one JSON block per line. `key` names the conversation.
void axio_transcript_set(void *view,const char *key,const char *lines,size_t length) {
    NSString *all=[[NSString alloc] initWithBytes:lines length:length encoding:NSUTF8StringEncoding];
    NSArray *split=all.length?[all componentsSeparatedByString:@"\n"]:@[];
    [transcript(view) show:split key:@(key)];
}
// A prompt was just sent, so its reply is what the reader wants next.
void axio_transcript_follow(void *view, uint64_t sent) {
    transcript(view).sent=sent;
    transcript(view).follow=YES;
}
// The reader opened or closed something on screen, so nothing above it moves.
void axio_transcript_hold(void *view) {
    transcript(view).hold=YES;
}
// Whether the reader only waits for what comes next.
bool axio_transcript_following(void *view) {
    return [transcript(view) following];
}
uint64_t axio_transcript_stamp(void *view) {
    return transcript(view).selectionStamp;
}
bool axio_transcript_chosen_since(void *view,uint64_t stamp) {
    AxioTranscript *text=transcript(view);
    return text.pressed || (text.selectedRange.length && text.selectionStamp!=stamp);
}
void axio_transcript_start(void *view) {
    AxioTranscript *text=transcript(view);
    text.follow=NO;
    text.sent=0;
    text.selectedRange=NSMakeRange(0,0);
    [text scrollPoint:NSZeroPoint];
    [text forgetQuestion];
    [text fit];
}
void axio_transcript_latest(void *view) {
    AxioTranscript *text=transcript(view);
    [text forgetQuestion];
    text.selectedRange=NSMakeRange(0,0);
    [text latest];
}
bool axio_transcript_step(void *view,bool forward) {
    return [transcript(view) step:forward];
}
// Start the walk from the edge that focus arrived over.
void axio_transcript_enter(void *view,bool forward) {
    AxioTranscript *text=transcript(view);
    text.selectedRange=NSMakeRange(forward?0:text.textStorage.length,0);
}
bool axio_transcript_activate(void *view) {
    return [transcript(view) activate];
}
void axio_transcript_leave_link(void *view) {
    [transcript(view) leaveLink];
}
void axio_announce(const char *text) {
    id target=NSApp.mainWindow?:NSApp.windows.firstObject;
    if (!target) return;
    NSAccessibilityPostNotificationWithUserInfo(target,NSAccessibilityAnnouncementRequestedNotification,
        @{NSAccessibilityAnnouncementKey:@(text),NSAccessibilityPriorityKey:@(NSAccessibilityPriorityMedium)});
}

void axio_transcript_searching(void *view, bool searching) {
    transcript(view).searching=searching;
}
