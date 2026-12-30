#import "../src/Find.m"
#import "../src/Transcript.m"

static NSMutableArray<NSString *> *followed;
static BOOL aboveEnd;
static int positions;
void axio_transcript_position(void *context, bool above) {
    aboveEnd = above;
    positions++;
}
void axio_transcript_link(void *context, const char *href) {
    [followed addObject:@(href)];
}

static void expect(BOOL condition, const char *message) {
    if (!condition) {
        fprintf(stderr, "TranscriptView: %s\n", message);
        exit(1);
    }
}

static NSString *ofTurn(int turn, NSString *kind, NSArray *runs, NSString *action) {
    NSDictionary *value = @{@"k": kind, @"n": @1, @"q": @NO, @"r": runs, @"l": @"sh",
        @"a": action ?: NSNull.null, @"t": @(turn)};
    NSData *data = [NSJSONSerialization dataWithJSONObject:value options:0 error:NULL];
    return [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
}
static NSString *block(NSString *kind, NSArray *runs, NSString *action) {
    return ofTurn(0, kind, runs, action);
}
static NSArray *run(NSString *text, int style, NSString *href) {
    return @[text, @(style), href ?: NSNull.null];
}
static NSString *asked(int turn) {
    return ofTurn(turn, @"prompt", @[run(@"Where is the tide set?", 0, nil)], nil);
}
static void show(void *view, const char *key, NSArray<NSString *> *lines) {
    const char *joined = [lines componentsJoinedByString:@"\n"].UTF8String;
    axio_transcript_set(view, key, joined, strlen(joined));
}
static NSFont *fontAt(void *view, NSString *needle) {
    NSTextStorage *storage = transcript(view).textStorage;
    NSRange range = [storage.string rangeOfString:needle];
    expect(range.location != NSNotFound, "expected text is missing");
    return [storage attribute:NSFontAttributeName atIndex:range.location effectiveRange:NULL];
}
static CGFloat top(void *view) {
    return ((__bridge NSScrollView *)view).contentView.bounds.origin.y;
}

// Lines wrap again at another width, so the same words may start further in.
static void checkRow(void *view, AxioReadingPosition was) {
    AxioTranscript *text=transcript(view);
    NSUInteger glyph=[text.layoutManager glyphIndexForCharacterAtIndex:was.character];
    NSRect row=[text.layoutManager lineFragmentRectForGlyphAtIndex:glyph effectiveRange:NULL];
    CGFloat into=top(view)-text.textContainerOrigin.y-NSMinY(row);
    expect(into>-1 && into<NSHeight(row), "a change of room lost the line being read");
}

// Where the last message starts, with the space above its fill.
static CGFloat sentTop(void *view) {
    AxioTranscript *text=transcript(view);
    NSUInteger you=[text.string rangeOfString:@"You\n" options:NSBackwardsSearch].location;
    NSUInteger titleGlyph=[text.layoutManager glyphIndexForCharacterAtIndex:you];
    NSRect label=[text.layoutManager lineFragmentUsedRectForGlyphAtIndex:titleGlyph effectiveRange:NULL];
    return NSMinY(label)+text.textContainerOrigin.y-8-12*text.textScale;
}
static void checkPromptGap(void *view) {
    expect(fabs(sentTop(view)-top(view))<1, "sent message lacks the scaled space above its fill");
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        followed = [NSMutableArray array];
        const char *palette = "{\"text\":4042455295,\"secondary\":3251165439,\"muted\":2847065343,"
            "\"link\":2595880959,\"success\":2279718399,\"warning\":3937894143,\"panel\":269554175,"
            "\"prompt\":539573247,\"code\":303307519,\"rule\":724449279,\"selection\":2360279864}";
        void *view = axio_transcript_create((void *)1, palette);
        AxioTranscript *text = transcript(view);

        NSString *prompt = block(@"prompt", @[run(@"Where is the tide set?", 0, nil)], nil);
        NSString *head = block(@"head", @[run(@"Axio", 1, nil), run(@"  Responding", 16, nil),
            run(@"Copy", 0, @"axio:copy/0")], nil);
        NSString *heading = block(@"h", @[run(@"Findings", 0, nil)], nil);
        NSString *body = block(@"p", @[run(@"See ", 0, nil), run(@"tide.rs", 0, @"src/tide.rs"),
            run(@" and ", 0, nil), run(@"height", 4, nil)], nil);
        NSString *code = block(@"code", @[run(@"cargo test\n  --locked", 0, nil)], @"axio:code/0/0");
        show(view, "chat 1 0", @[prompt, head, heading, body, code]);

        NSString *shown = text.string;
        NSUInteger order[] = {
            [shown rangeOfString:@"Where is the tide set?"].location,
            [shown rangeOfString:@"Axio"].location,
            [shown rangeOfString:@"Findings"].location,
            [shown rangeOfString:@"See tide.rs and height"].location,
            [shown rangeOfString:@"cargo test\n  --locked"].location,
        };
        for (int i = 0; i < 5; i++) {
            expect(order[i] != NSNotFound, "a block is missing or its text was altered");
            expect(i == 0 || order[i - 1] < order[i], "blocks are out of order");
        }
        expect(!text.editable && text.selectable, "the conversation must be selectable and read-only");
        expect(fontAt(view, @"Findings").pointSize > fontAt(view, @"See ").pointSize,
            "a heading is no larger than body text");
        expect(fontAt(view, @"cargo test").fixedPitch && fontAt(view, @"height").fixedPitch,
            "code is not in a fixed-width font");
        expect(!fontAt(view, @"See ").fixedPitch, "body text is in the code font");
        NSRange link = [shown rangeOfString:@"tide.rs"];
        text.selectedRange=link;
        // Copy feedback is paint only. The label stays one working link
        // and the conversation still has the same character positions.
        CGFloat beforeCopy=top(view);
        for (NSString *href in @[@"axio:copy/0",@"axio:code/0/0"]) {
            axio_transcript_copied(view,href.UTF8String);
            NSRange mark=[text copiedRange];
            expect(mark.length && [[text.textStorage attribute:NSLinkAttributeName
                atIndex:mark.location effectiveRange:NULL] isEqual:href], "marked the wrong copy link");
            expect([text.string isEqual:shown] && top(view)==beforeCopy &&
                NSEqualRanges(text.selectedRange,link), "copy moved or edited the selection");
        }
        axio_transcript_copied(view,NULL);
        expect(![text copiedRange].length, "copy feedback stayed after the next action");
        axio_transcript_scale(view,1.5);
        expect(NSEqualRanges(text.selectedRange,link) && [text.string isEqual:shown],
            "zoom lost the selected link");
        expect(fontAt(view,@"See ").pointSize==21 && fontAt(view,@"Findings").pointSize==30 &&
            fontAt(view,@"height").fixedPitch && fabs(fontAt(view,@"height").pointSize-19.5)<0.01,
            "zoom must apply to body, headings and inline code");
        show(view,"chat 1 0",@[prompt,head,heading,body,code,block(@"p",@[run(@"New reply",0,nil)],nil)]);
        expect(fontAt(view,@"New reply").pointSize==21,"new content reverted to default size");
        axio_transcript_scale(view,1);
        show(view,"chat 1 0",@[prompt,head,heading,body,code]);
        expect(fontAt(view,@"See ").pointSize==14,"reset did not restore the original size");
        expect([[text.textStorage attribute:NSLinkAttributeName atIndex:link.location effectiveRange:NULL]
            isEqual:@"src/tide.rs"], "a link lost its destination");

        NSString *timed=block(@"head",@[run(@"Axio   Responding ",0,nil),
            run(@"\u2007\u2007\u2007\u2007\u2007\u2007",128,nil)],nil);
        NSString *pause=block(@"label",@[run(@"\u2007\u2007\u2007\u2007\u2007\u2007",128,nil)],nil);
        show(view,"timed",@[prompt,timed,body,pause]);
        text.selectedRange=[text.string rangeOfString:@"tide.rs"];
        NSRange choice=text.selectedRange;
        NSString *timedText=[text.string copy];
        CGFloat heldTop=top(view);
        axio_transcript_time(view,"0:59",false);
        expect(!NSIsEmptyRect([text clockRect]), "no room for the reply clock");
        NSRect reserved=[text pauseRect];
        expect(!NSIsEmptyRect(reserved) && NSMinY(reserved)>NSMaxY([text clockRect]),
            "a pause has no room below the reply");
        axio_transcript_time(view,"1:00",true);
        expect(text.thinking && NSEqualRects([text pauseRect],reserved),
            "a pause changed the space below the reply");
        expect([text.elapsed isEqual:@"1:00"] && [text.string isEqual:timedText] &&
            NSEqualRanges(text.selectedRange,choice) && top(view)==heldTop,
            "the clock edited the reply, moved it or lost a selection");
        show(view,"chat 1 0",@[prompt,head,heading,body,code]);
        expect(NSIsEmptyRect([text clockRect]) && NSIsEmptyRect([text pauseRect]),
            "a new chat inherited a timer or pause");

        // A reply that grows must leave everything above it alone.
        NSRange picked = [shown rangeOfString:@"tide set"];
        text.selectedRange = picked;
        // Everything up to the end of the paragraph before the code block.
        NSUInteger kept = NSMaxRange([shown rangeOfString:@"See tide.rs and height\n"]);
        NSAttributedString *before = [text.textStorage attributedSubstringFromRange:NSMakeRange(0, kept)];
        NSString *grown = block(@"code", @[run(@"cargo test\n  --locked\n  --offline", 0, nil)], @"axio:code/0/0");
        NSString *after = block(@"p", @[run(@"Done.", 0, nil)], nil);
        show(view, "chat 1 0", @[prompt, head, heading, body, grown, after]);
        expect([[text.textStorage attributedSubstringFromRange:NSMakeRange(0, kept)] isEqualToAttributedString:before],
            "text above a growing reply changed");
        expect(NSEqualRanges(text.selectedRange, picked), "a selection above a growing reply was lost");
        expect([text.string containsString:@"--offline"] && [text.string containsString:@"Done."],
            "new text did not appear");

        uint64_t readingAtClick=axio_transcript_stamp(view);
        expect(!axio_transcript_chosen_since(view,readingAtClick), "pre-existing selection blocked the click");
        show(view, "chat 1 0", @[prompt, head, heading, body, grown]);
        axio_transcript_restore(view,0,0,picked.location,NSMaxRange(picked));
        expect(!axio_transcript_chosen_since(view,readingAtClick), "layout counted as a selection");
        text.selectedRange=[text.string rangeOfString:@"Findings"];
        expect(axio_transcript_chosen_since(view,readingAtClick), "a later selection would be cleared");
        text.selectedRange=NSMakeRange(0,0);
        expect(!axio_transcript_chosen_since(view,readingAtClick), "an empty selection blocked the result");
        text.pressed=YES;
        expect(axio_transcript_chosen_since(view,readingAtClick), "a press did not protect a new selection");
        text.pressed=NO;
        // Tab walks links in order and Return follows the one selected.
        axio_transcript_enter(view, true);
        expect(!axio_transcript_activate(view), "activated with no link selected");
        NSArray *wanted = @[@"axio:copy/0", @"src/tide.rs", @"axio:code/0/0"];
        for (NSString *href in wanted) {
            expect(axio_transcript_step(view, true), "a link was skipped going forward");
            expect(axio_transcript_activate(view), "the selected link did not activate");
            expect([followed.lastObject isEqualToString:href], "links were visited out of order");
        }
        expect(!axio_transcript_step(view, true), "stepped past the last link");
        axio_transcript_enter(view, false);
        expect(axio_transcript_step(view, false) && axio_transcript_activate(view)
            && [followed.lastObject isEqualToString:@"axio:code/0/0"], "walking back did not start at the last link");
        expect(followed.count == 4, "a link fired more than once");
        // The keyboard can come back by itself. Return then follows nothing,
        // and Tab finds the same link again.
        axio_transcript_leave_link(view);
        expect(!axio_transcript_activate(view), "a link stayed selected");
        expect(axio_transcript_step(view, true) && axio_transcript_activate(view)
            && [followed.lastObject isEqualToString:@"axio:code/0/0"], "Tab lost the place of the link");
        NSRange passage = [text.string rangeOfString:@"tide set"];
        text.selectedRange = passage;
        axio_transcript_leave_link(view);
        expect(NSEqualRanges(text.selectedRange, passage), "selected text was lost with a link");

        // While reading earlier text the view stays put. At the end it follows.
        NSScrollView *scroll = (__bridge NSScrollView *)view;
        NSMutableArray *many = [NSMutableArray arrayWithArray:@[prompt, head]];
        for (int i = 0; i < 80; i++)
            [many addObject:block(@"p", @[run([NSString stringWithFormat:@"Line %d of the reply.", i], 0, nil)], nil)];
        show(view, "chat 1 1", many);
        expect(top(view) > 0, "a newly shown conversation did not open at its end");
        [text scrollPoint:NSZeroPoint];
        [scroll reflectScrolledClipView:scroll.contentView];
        expect(top(view) == 0, "could not scroll to the start");
        expect(aboveEnd, "scrolling up did not offer Latest");
        [many addObject:block(@"p", @[run(@"More arrives.", 0, nil)], nil)];
        show(view, "chat 1 1", many);
        expect(top(view) == 0, "the view jumped while earlier text was being read");
        [text scrollPoint:NSMakePoint(0, NSHeight(text.frame))];
        CGFloat end = top(view);
        expect(!aboveEnd, "Latest stayed after scrolling to the end");
        for (int i = 0; i < 3; ++i) {
            [text scrollPoint:NSMakePoint(0, end-4)];
            expect(aboveEnd && ![text following] && top(view)==end-4, "four pixels up");
            [text scrollPoint:NSMakePoint(0, end)];
            expect(!aboveEnd && [text following] && top(view)==end, "four pixels down");
        }
        text.pressed=YES;
        [text scrollPoint:NSMakePoint(0, end-4)];
        expect(!aboveEnd, "Latest appeared during a drag");
        text.pressed=NO;
        expect(aboveEnd, "Latest did not appear on release");
        text.pressed=YES;
        [text scrollPoint:NSMakePoint(0, end)];
        expect(aboveEnd, "Latest went away during a drag");
        text.pressed=NO;
        expect(!aboveEnd, "Latest did not go away on release");
        positions=0;
        [many addObject:block(@"p", @[run(@"And more.", 0, nil)], nil)];
        show(view, "chat 1 1", many);
        expect(top(view) > end, "the view did not follow new text at the end");
        expect(positions==1 && !aboveEnd, "reported intermediate positions while adding a line");
        [many addObject:pause];
        show(view, "chat 1 1", many);
        {
            CGFloat y=top(view);
            expect(y>0, "the reply did not fill the view");
            CGFloat height=NSHeight(text.frame);
            NSString *words=[text.string copy];
            for (NSNumber *at in @[@(y),@(y/3)]) {
                [text scrollPoint:NSMakePoint(0,at.doubleValue)];
                CGFloat here=top(view);
                for (NSNumber *visible in @[@NO,@YES,@NO,@YES]) {
                    axio_transcript_time(view,"1:10",visible.boolValue);
                    expect(text.thinking==visible.boolValue && top(view)==here &&
                        NSHeight(text.frame)==height && [text.string isEqual:words],
                        "a pause moved or edited the text");
                }
            }
        }
        [many removeLastObject];
        show(view, "chat 1 1", many);
        axio_transcript_latest(view);

        NSSize full=scroll.frame.size;
        positions=0;
        axio_transcript_scale(view,1.5);
        expect(positions==1 && !aboveEnd, "reported intermediate positions while zooming");
        expect([text following] && !aboveEnd, "zoom stopped following");
        [scroll setFrameSize:NSMakeSize(full.width-200,full.height)];
        expect([text following] && !aboveEnd, "a wider side panel stopped following");
        [scroll setFrameSize:NSMakeSize(full.width-200,full.height-100)];
        expect([text following] && !aboveEnd, "a longer prompt stopped following");
        [scroll setFrameSize:full];
        axio_transcript_scale(view,1);
        expect([text following] && !aboveEnd, "returning to the original size stopped following");

        // Resizing can change which edge is visible without scrolling a pixel.
        NSArray *shortChat=[many subarrayWithRange:NSMakeRange(0,12)];
        show(view,"short",shortChat);
        [text scrollPoint:NSZeroPoint];
        CGFloat needed=NSHeight(text.frame);
        [scroll setFrameSize:NSMakeSize(full.width,needed-20)];
        [text scrollPoint:NSZeroPoint];
        expect(aboveEnd, "the last row should be just out of sight");
        [scroll setFrameSize:NSMakeSize(full.width,needed+20)];
        expect([text atEnd] && !aboveEnd, "Latest stayed after growing to fit the chat");
        text.selectedRange=NSMakeRange(0,3);
        [scroll setFrameSize:NSMakeSize(full.width,needed-20)];
        expect(aboveEnd && ![text atEnd], "shrinking on selected words did not offer Latest");
        [scroll setFrameSize:NSMakeSize(full.width,needed+20)];
        for (int find=0;find<=1;find++) {
            text.searching=find;
            if (find) text.selectedRange=NSMakeRange(0,0);
            axio_transcript_scale(view,1.5);
            text.searching=NO;
            expect(![text atEnd] && aboveEnd, "zoom while selecting or finding did not offer Latest");
            axio_transcript_scale(view,1);
            expect(!aboveEnd && [text atEnd], "Latest stayed after zooming back");
        }
        [scroll setFrameSize:full];

        // A link reached with Tab or a search hit must clear the lower strip.
        NSMutableArray *links=[NSMutableArray array];
        for (int i=0;i<30;i++) [links addObject:block(@"p",@[run(@"Read",0,@"tide.rs")],nil)];
        show(view,"links",links);
        for (int find=0;find<=1;find++) {
            axio_transcript_start(view);
            for (int i=0;i<30;i++) {
                if (find) {
                    size_t index=0;
                    expect(axio_find(view,"Read",4,1,&index,(AxioMatch){0})==30 && index==i+1,
                        "Find missed a link");
                } else expect(axio_transcript_step(view,true), "Tab missed a link");
                NSRange glyphs=[text.layoutManager glyphRangeForCharacterRange:text.selectedRange
                    actualCharacterRange:NULL];
                NSRect hit=[text.layoutManager boundingRectForGlyphRange:glyphs inTextContainer:text.textContainer];
                CGFloat bottom=NSMaxY(hit)+text.textContainerOrigin.y;
                expect(!aboveEnd || bottom<=NSMaxY(scroll.contentView.bounds)-32,
                    "a focused link or match is behind Latest");
            }
        }

        // Reading inside the block that is still growing holds the view too.
        NSMutableString *paragraph = [NSMutableString string];
        for (int i = 0; i < 120; i++) [paragraph appendFormat:@"Sentence %d of one long paragraph. ", i];
        NSMutableArray *growing = [NSMutableArray arrayWithArray:@[prompt, head,
            block(@"p", @[run(paragraph, 0, nil)], nil)]];
        show(view, "chat 1 3", growing);
        [text scrollPoint:NSMakePoint(0, NSHeight(text.frame) / 2)];
        [scroll reflectScrolledClipView:scroll.contentView];
        AxioReadingPosition original=readingPosition(text);
        axio_transcript_scale(view,1.5);
        NSUInteger glyph=[text.layoutManager glyphIndexForCharacterAtIndex:original.character];
        NSRect line=[text.layoutManager lineFragmentRectForGlyphAtIndex:glyph effectiveRange:NULL];
        expect(fabs(line.origin.y+text.textContainerOrigin.y+original.offset-top(view))<2,
            "resizing lost the top of the paragraph being read");
        axio_transcript_scale(view,1);
        CGFloat reading = top(view);
        expect(reading > 0, "could not scroll into the paragraph");
        [paragraph appendString:@"One more sentence arrives."];
        growing[2] = block(@"p", @[run(paragraph, 0, nil)], nil);
        show(view, "chat 1 3", growing);
        expect(top(view) == reading, "the view moved while the growing block was being read");

        axio_transcript_latest(view);
        CGFloat held = top(view);
        NSRange words = [text.string rangeOfString:@"Sentence 119"];
        text.pressed = YES;
        [paragraph appendString:[@"" stringByPaddingToLength:200 withString:@" more" startingAtIndex:0]];
        growing[2] = block(@"p", @[run(paragraph, 0, nil)], nil);
        show(view, "chat 1 3", growing);
        expect(top(view) == held && !axio_transcript_following(view), "followed before the drag began");
        text.selectedRange = words;
        text.pressed = NO;
        [paragraph appendString:[@"" stringByPaddingToLength:1500 withString:@" more" startingAtIndex:0]];
        growing[2] = block(@"p", @[run(paragraph, 0, nil)], nil);
        show(view, "chat 1 3", growing);
        expect(top(view) == held && NSEqualRanges(text.selectedRange, words),
            "streaming moved the view or lost a selection in the growing paragraph");
        text.selectedRange = NSMakeRange(words.location, 0);
        [paragraph appendString:@" Following again."];
        growing[2] = block(@"p", @[run(paragraph, 0, nil)], nil);
        show(view, "chat 1 3", growing);
        expect(top(view) > held && [text atEnd], "clearing the selection did not resume following");
        [text scrollPoint:NSMakePoint(0, top(view)-4)];
        expect(!axio_transcript_following(view), "even a short scroll up stops following");

        text.searching=YES;
        size_t current=0;
        expect(axio_find(view,"Sentence 119",12,0,&current,(AxioMatch){0})==1, "last sentence not found");
        NSRange match=text.selectedRange;
        CGFloat anchored=top(view);
        [paragraph appendString:[@" Continuing the reply." stringByPaddingToLength:3000 withString:@" more" startingAtIndex:0]];
        growing[2]=block(@"p", @[run(paragraph,0,nil)],nil);
        show(view,"chat 1 3",growing);
        expect(top(view)==anchored && NSEqualRanges(text.selectedRange,match),
            "streaming moved the reader or lost the selected match inside a changing block");
        expect(axio_find(view,"Continuing",10,2,&current,(AxioMatch){0})==1 && current==0 &&
            top(view)==anchored, "a passive recount must not jump to a new match");
        text.searching=NO;
        axio_transcript_latest(view);
        expect([text atEnd] && !text.selectedRange.length && [text following] && !aboveEnd,
            "jump to latest must clear the selection and resume following");

        axio_transcript_start(view);
        expect(top(view)==0 && text.selectedRange.location==0 && text.selectedRange.length==0,
            "showing older history must start at the newly revealed messages");
        [paragraph appendString:@" Later."];
        growing[2]=block(@"p", @[run(paragraph,0,nil)],nil);
        show(view,"chat 1 3",growing);
        expect(top(view)==0,"streaming pulled the reader away from older messages");

        show(view, "chat 1 4", @[body, prompt]);
        expect(axio_find(view,"tide",4,3,&current,(AxioMatch){0})==2 && current==2 &&
            NSEqualRanges(text.selectedRange,[text.string rangeOfString:@"tide" options:NSBackwardsSearch]),
            "a saved prompt match selected the earlier reply instead");
        expect(axio_find(view,"tide",4,-1,&current,(AxioMatch){0})==2 && current==1,
            "normal Find navigation must still visit replies");

        show(view,"paged",@[block(@"label",@[run(@"Tide",0,nil)],nil),
            block(@"p",@[run(@"Café ",0,nil),run(@"tide",1,nil)],nil),prompt]);
        expect(axio_message_count("Café tide",10,"cafe\u0301 tide",11)==1,
               "background matching must handle canonical equivalents");
        expect(axio_message_find(view,"tide",4,1,&current)==2 && current==1 &&
            NSEqualRanges(text.selectedRange,[text.string rangeOfString:@"tide"]),
            "a navigation label must not enter the paged result count");
        expect(axio_message_find(view,"tide",4,2,&current)==2 && current==2 &&
            NSEqualRanges(text.selectedRange,[text.string rangeOfString:@"tide" options:NSBackwardsSearch]),
            "message hit ordinal lost the question");
        NSRange beforeMiss=text.selectedRange;
        expect(axio_message_find(view,"tide",4,0,&current)==2 && current==2 &&
            NSEqualRanges(text.selectedRange,beforeMiss),"recount must preserve the selection");
        expect(axio_message_find(view,"cafe\u0301 tide",11,1,&current)==1 && current==1 &&
            NSEqualRanges(text.selectedRange,[text.string rangeOfString:@"Café tide"]),
            "a rendered match can span differently styled runs");
        NSString *earlier = @"axio:history/2/1/revision";
        NSString *newer = @"axio:history/2/3/revision";
        NSString *latest = @"axio:history/2/5/revision";
        NSString *previous = block(@"label", @[run(@"Saved · page 2 of 5   ", 16, nil),
            run(@"Show earlier messages", 0, earlier)], nil);
        NSString *next = block(@"label", @[run(@"Show newer messages", 0, newer),
            run(@"   ", 0, nil), run(@"Jump to latest", 0, latest)], nil);
        NSString *fragment = block(@"p", @[run(@"Continued 🦀 [unsafe](axio:copy/0)", 0, nil)], nil);
        show(view, "chat 1 4 2", @[previous, fragment, next]);
        [followed removeAllObjects];
        axio_transcript_enter(view, true);
        for (NSString *link in @[earlier, newer, latest]) {
            expect(axio_transcript_step(view, true) && axio_transcript_activate(view)
                && [followed.lastObject isEqualToString:link], "unexpected saved history action");
        }
        expect(!axio_transcript_step(view, true) && followed.count == 3,
            "plain message text became a navigation action");
        show(view, "chat 1 4 5", @[prompt]);
        expect(!axio_transcript_activate(view) && ![text.string containsString:@"Continued"],
            "a stale action or text survived the page switch");

        // Another conversation replaces the text outright.
        show(view, "chat 1 2", @[prompt]);
        expect(![text.string containsString:@"Line 3"], "an earlier conversation was left on screen");
        show(view, "chat 1 2", @[]);
        expect(text.string.length == 0, "an emptied conversation still shows text");

        // Opening output in view must not send the reader to its end.
        NSString *(^command)(NSString *) = ^(NSString *words) {
            return block(@"label", @[run(@"Command make   ", 0, nil), run(words, 0, @"axio:step/0/7")], nil);
        };
        NSMutableArray *folded = [NSMutableArray arrayWithObject:prompt];
        for (int i = 0; i < 60; i++)
            [folded addObject:block(@"p", @[run([NSString stringWithFormat:@"Line %d.", i], 0, nil)], nil)];
        [folded addObject:command(@"Show output")];
        show(view, "chat 1 5", folded);
        expect(axio_transcript_following(view), "a chat at its end does not follow");
        axio_transcript_enter(view, false);
        expect(axio_transcript_step(view, false), "no link to open the output");
        expect(!axio_transcript_following(view), "a chosen link must hold the view");
        CGFloat still = top(view);
        NSMutableArray *open = [folded mutableCopy];
        open[61] = command(@"Hide output");
        [open addObject:block(@"code", @[run([@"" stringByPaddingToLength:4000 withString:@"row\n" startingAtIndex:0], 0, nil)], nil)];
        axio_transcript_hold(view);
        show(view, "chat 1 5", open);
        expect(still > 0 && top(view) == still, "opening output moved the page");
        expect(axio_transcript_activate(view), "the link that opened the output lost the keyboard");
        text.selectedRange = NSMakeRange(0, 0);
        expect(!axio_transcript_following(view), "output below the view counts as read");
        axio_transcript_hold(view);
        show(view, "chat 1 5", folded);
        expect(top(view) == still && axio_transcript_following(view), "closing output moved the page");
        [folded addObject:block(@"p", @[run(@"Then this.", 0, nil)], nil)];
        show(view, "chat 1 5", folded);
        expect(top(view) > still, "the hold outlived the change it was for");

        // A direct send starts a fresh screen. The extent, never blank text,
        // fills the space left for the reply.
        show(view, "outgoing", many);
        CGFloat oldEnd = top(view);
        [many addObject:asked(1)];
        [many addObject:head];
        axio_transcript_follow(view, 1);
        show(view, "outgoing", many);
        CGFloat sent = top(view);
        expect(sent > oldEnd+250, "the new prompt did not start a fresh screen");
        checkPromptGap(view);
        [many addObject:body];
        show(view, "outgoing", many);
        expect(top(view) == sent && [text atEnd], "the first words moved the question");
        [many addObject:block(@"p", @[run(paragraph, 0, nil)], nil)];
        show(view, "outgoing", many);
        expect(top(view) > sent && [text atEnd], "following did not resume as the answer filled the screen");
        axio_transcript_scale(view, 1.5);
        [many addObject:asked(2)];
        axio_transcript_follow(view, 2);
        show(view, "outgoing", many);
        checkPromptGap(view);
        [text scrollPoint:NSMakePoint(0, top(view)-35)];
        CGFloat manual = top(view);
        [many addObject:body];
        show(view, "outgoing", many);
        expect(top(view) == manual && ![text following], "a turn pulled the reader back after a scroll");
        show(view, "other", @[prompt, head, body]);
        expect(top(view) == 0, "a short chat inherited blank space");

        // The terminal, the message box, the window and the text size change the
        // room around a question just sent. It stays until the reply needs it.
        axio_transcript_scale(view, 1);
        NSMutableArray *sending = [NSMutableArray array];
        for (int i = 0; i < 60; i++)
            [sending addObject:block(@"p", @[run([NSString stringWithFormat:@"Line %d %@", i, paragraph], 0, nil)], nil)];
        show(view, "room", sending);
        [sending addObjectsFromArray:@[asked(3), head]];
        axio_transcript_follow(view, 3);
        show(view, "room", sending);
        checkPromptGap(view);
        NSSize rooms[] = {{full.width, full.height-150}, full, {full.width, full.height+180}, {430, full.height},
            {430, full.height-150}, full};
        for (int words = 0; words < 2; words++) {
            for (int i = 0; i < 6; i++) {
                [scroll setFrameSize:rooms[i]];
                checkPromptGap(view);
                expect([text following] && [text atEnd] && !aboveEnd, "a change of room stopped following");
            }
            for (NSNumber *scale in @[@1.5, @0.85, @1]) {
                axio_transcript_scale(view, scale.doubleValue);
                checkPromptGap(view);
                expect([text following] && [text atEnd] && !aboveEnd, "zoom after sending stopped following");
            }
            [sending addObject:body];
            show(view, "room", sending);
            checkPromptGap(view);
        }

        // Lines that come or go above the question move it, not the reader.
        [sending insertObject:block(@"label", @[run(@"Saved", 0, nil)], nil) atIndex:0];
        show(view, "room", sending);
        checkPromptGap(view);
        [scroll setFrameSize:rooms[2]];
        checkPromptGap(view);
        [scroll setFrameSize:full];

        // Messages from before this window come above it, and the oldest turn
        // makes room for a new one. It is still the question that was sent.
        NSArray *saved = @[asked(0), head, body, asked(0), head, body];
        [sending insertObjects:saved atIndexes:[NSIndexSet indexSetWithIndexesInRange:NSMakeRange(0, 6)]];
        show(view, "room", sending);
        checkPromptGap(view);
        [sending removeObjectsInRange:NSMakeRange(0, 3)];
        show(view, "room", sending);
        checkPromptGap(view);
        [scroll setFrameSize:rooms[0]];
        checkPromptGap(view);
        [scroll setFrameSize:full];

        // Somebody who scrolled away stays there, and finds the question again
        // at the end.
        for (int selecting = 0; selecting < 2; selecting++) {
            if (selecting) text.selectedRange = [text.string rangeOfString:@"Line 59"];
            else [text scrollPoint:NSMakePoint(0, top(view)-300)];
            CGFloat away = top(view);
            for (int i = 0; i < 6; i++) {
                AxioReadingPosition row = readingPosition(text);
                [scroll setFrameSize:rooms[i]];
                expect(![text following], "a change of room pulled the reader back");
                checkRow(view, row);
                if (i < 3) expect(fabs(top(view)-away) < 1, "a change of height moved the reader");
            }
            for (NSNumber *scale in @[@1.5, @1]) {
                AxioReadingPosition row = readingPosition(text);
                axio_transcript_scale(view, scale.doubleValue);
                expect(![text following], "zoom pulled the reader back");
                checkRow(view, row);
            }
            [scroll setFrameSize:rooms[0]];
            text.selectedRange = NSMakeRange(0, 0);
            [text scrollPoint:NSMakePoint(0, NSHeight(text.frame))];
            checkPromptGap(view);
            [scroll setFrameSize:full];
            checkPromptGap(view);
        }

        // Latest and a full view end it.
        axio_transcript_latest(view);
        CGFloat plain = top(view);
        [scroll setFrameSize:rooms[2]];
        expect(fabs(plain-top(view)-180) < 1 && [text atEnd], "Latest kept space below the reply");
        [scroll setFrameSize:full];
        [sending addObjectsFromArray:@[asked(4), head]];
        axio_transcript_follow(view, 4);
        show(view, "room", sending);
        checkPromptGap(view);
        [sending addObject:block(@"p", @[run(paragraph, 0, nil)], nil)];
        show(view, "room", sending);
        CGFloat filled = top(view);
        [scroll setFrameSize:rooms[2]];
        expect(fabs(filled-top(view)-180) < 1 && [text atEnd], "space came back below a reply that filled the view");
        [scroll setFrameSize:full];

        // In a lower view only new words end it. The same words in another
        // style don't.
        NSSize low = NSMakeSize(full.width, 90);
        [sending addObjectsFromArray:@[asked(5), head, body]];
        axio_transcript_follow(view, 5);
        show(view, "room", sending);
        checkPromptGap(view);
        [scroll setFrameSize:low];
        expect(NSHeight(text.frame) > sentTop(view)+90, "the low view has room for the whole reply");
        sending[sending.count-2] = block(@"head", @[run(@"Axio", 1, nil), run(@"  Responding", 32, nil),
            run(@"Copy", 0, @"axio:copy/0")], nil);
        show(view, "room", sending);
        [scroll setFrameSize:full];
        checkPromptGap(view);
        [scroll setFrameSize:low];
        [sending addObject:body];
        show(view, "room", sending);
        [scroll setFrameSize:full];
        expect([text atEnd] && top(view) < sentTop(view)-20, "words that needed more room left space below them");

        // It lets go of a question that is gone, and when the start is shown.
        for (int gone = 0; gone < 2; gone++) {
            NSArray *before = [sending copy];
            [sending addObjectsFromArray:@[asked(6+gone), head]];
            axio_transcript_follow(view, 6+gone);
            show(view, "room", sending);
            checkPromptGap(view);
            if (gone) show(view, "room", before);
            else axio_transcript_start(view);
            expect(gone || top(view) == 0, "the start is not shown");
            [text scrollPoint:NSMakePoint(0, NSHeight(text.frame))];
            CGFloat end = top(view);
            axio_transcript_latest(view);
            expect(fabs(top(view)-end) < 1, "space stayed for a question that is not held");
            [sending setArray:before];
        }

        // A question whose turn is not in the text yet holds nothing, also when
        // fixed scroll bars change the width during that change.
        scroll.scrollerStyle = NSScrollerStyleLegacy;
        for (int shorter = 0; shorter < 2; shorter++) {
            show(view, "room", shorter ? sending : @[prompt, head]);
            axio_transcript_follow(view, 99);
            show(view, "room", shorter ? @[prompt, head] : sending);
            [text scrollPoint:NSMakePoint(0, NSHeight(text.frame))];
            CGFloat end = top(view);
            axio_transcript_latest(view);
            expect(fabs(top(view)-end) < 1, "space was kept for a turn that is not in the text");
        }

        axio_transcript_release(view);
    }
    puts("TranscriptView passed");
    return 0;
}
