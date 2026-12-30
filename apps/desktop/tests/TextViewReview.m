#import "../src/Find.m"
#import "../src/TextView.m"

void axio_text_changed(void *context, bool edited) {}
bool axio_names_picture(const char *path) { return strstr(path,".png")!=NULL; }

static void load(void *view, const char *value, int mode) {
    axio_text_set(view, value, strlen(value), mode, "Review test", strlen("Review test"), 0, "");
}

static void expect(BOOL condition, const char *message) {
    if (!condition) {
        fprintf(stderr, "TextViewReview: %s\n", message);
        exit(1);
    }
}

static BOOL tinted(void *view, NSUInteger index) {
    return [textView(view).textStorage attribute:NSBackgroundColorAttributeName
        atIndex:index effectiveRange:NULL] != nil;
}

static NSUInteger tintedCharacters(void *view) {
    NSTextStorage *storage = textView(view).textStorage;
    __block NSUInteger count = 0;
    [storage enumerateAttribute:NSBackgroundColorAttributeName
        inRange:NSMakeRange(0, storage.length) options:0
        usingBlock:^(id value, NSRange range, BOOL *stop) {
            if (value) count += range.length;
        }];
    return count;
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        void *file = axio_text_create(NULL);
        for (int mode=0; mode<=3; mode+=3) {
            load(file, "tide", mode);
            expect(textView(file).textContainerInset.width+textView(file).textContainer.lineFragmentPadding==16,
                "editor.rs says that a draft starts 16 points into its view");
        }
        load(file, "🪸 café", 12);
        axio_focus_query(file);
        expect(NSEqualRanges(textView(file).selectedRange,NSMakeRange(0,textView(file).string.length)),
            "reopened project query must be ready to replace before attachment");
        [textView(file) insertText:@"tide" replacementRange:NSMakeRange(NSNotFound,0)];
        expect([textView(file).string isEqualToString:@"tide"], "typing must replace the project query");
        load(file, "🐚 tide\r\nsea\n", 1);
        size_t from=0,to=0;
        expect(!axio_selection(file,&from,&to),"empty selection");
        textView(file).selectedRange=NSMakeRange(3,6);
        expect(axio_selection(file,&from,&to) && from==5 && to==11,"selection uses UTF-8 offsets including CRLF");
        expect(axio_jump_line(file, 2) && axio_cursor(file)==9, "line jump must count Unicode and CRLF");
        expect(axio_current_line(file)==2, "current line after jump");
        expect(axio_jump_line(file, 3) && axio_cursor(file)==13, "trailing line");
        expect(!axio_jump_line(file, 4) && axio_cursor(file)==13, "no such line must preserve the caret");
        load(file, "new", 1);
        expect(axio_current_line(file)==1 && !axio_jump_line(file, 2), "line map leaked across files");
        [textView(file) insertText:@"a\nb" replacementRange:NSMakeRange(0,0)];
        expect(axio_current_line(file)==2 && axio_jump_line(file,2), "line map lost an edit");
        load(file, "一\nMessages 🌗 messages", 9);
        expect(!textView(file).editable && textView(file).selectable && !textView(file).field,
            "terminal snapshot needs a selectable, read-only document");
        axio_select_output(file);
        expect(NSEqualRanges(textView(file).selectedRange,NSMakeRange(0,textView(file).string.length)), "select all terminal output");
        size_t hit=0;
        expect(axio_find(file,"messages",8,-1,&hit,(AxioMatch){0})==2 && hit==2 &&
            NSEqualRanges(textView(file).selectedRange,NSMakeRange(14,8)), "terminal search selected the wrong text");
        // Use a private board and the formats the view offers for Copy.
        NSPasteboard *board=[NSPasteboard pasteboardWithUniqueName];
        NSTextView *output=textView(file);
        BOOL copied=[output writeSelectionToPasteboard:board types:output.writablePasteboardTypes];
        NSString *clip=[board stringForType:NSPasteboardTypeString];
        [board releaseGlobally];
        expect(copied && [clip isEqualToString:@"messages"], "Copy should include just the matching output");
        load(file, "🐚é雪\r\nSeA 🐚 sea SEA", 1);
        textView(file).selectedRange=NSMakeRange(5,0);
        expect(axio_current_column(file)==4,"column counts graphemes, not UTF-16 units");
        expect(axio_jump_to(file,1,3) && axio_cursor(file)==4,"jump over emoji and a composed letter");
        expect(!axio_jump_to(file,1,5) && axio_cursor(file)==4,"invalid column must preserve the caret");
        expect(!axio_jump_to(file,1,0) && !axio_jump_to(file,0,1),"positions start at one");
        expect(axio_jump_to(file,1,4) && axio_cursor(file)==5,"line end must exclude CRLF");
        expect(axio_jump_line(file,2) && axio_current_column(file)==1,"line start column");
        expect(axio_replace(file,"sea",3,"bay",3,false,(AxioMatch){0})==0,"no unrelated selection may be replaced");
        axio_find(file,"sea",3,0,&hit,(AxioMatch){0});
        expect(axio_replace(file,"sea",3,"bay",3,false,(AxioMatch){0})==1,"replace selected match");
        expect([textView(file).string isEqualToString:@"🐚é雪\r\nbay 🐚 sea SEA"], "single replacement changed a different match");
        NSRange beforeAll=textView(file).selectedRange;
        expect(axio_replace(file,"sea",3,"🌊",strlen("🌊"),true,(AxioMatch){0})==2,"replace all matches");
        expect([textView(file).string isEqualToString:@"🐚é雪\r\nbay 🐚 🌊 🌊"], "multi replacement changed unrelated text");
        expect(textView(file).undoManager.groupingLevel==0,"replace all left an undo group");
        [textView(file) undo:nil];
        expect([textView(file).string isEqualToString:@"🐚é雪\r\nbay 🐚 sea SEA"], "replace all must be one undo");
        expect(NSEqualRanges(beforeAll,textView(file).selectedRange),"Undo after Replace all lost the original selection");
        expect(axio_replace(file,"sea",3,"",0,true,(AxioMatch){0})==2,"empty replacement removes matches");
        load(file, "a👩‍💻a", 1);
        expect(axio_replace(file,"👩",strlen("👩"),"z",1,true,(AxioMatch){0})==0,"no partial grapheme replacement");
        NSData *huge=[NSMutableData dataWithLength:600000];
        expect(axio_replace(file,"a",1,huge.bytes,huge.length,true,(AxioMatch){0})<0,"refuse expansion beyond editor limit");
        expect([textView(file).string isEqualToString:@"a👩‍💻a"],"oversize replacement must be atomic");
        for (int mode=0; mode<=10; mode++) {
            if (mode==1) continue;
            load(file,"sea",mode);
            expect(axio_replace(file,"sea",3,"bay",3,true,(AxioMatch){0})<0 && [textView(file).string isEqualToString:@"sea"],"non-file content was editable via replace");
        }
        load(file, "+ literal\n- literal\n", 2);
        expect(!tintedCharacters(file), "source code was mistaken for review metadata");
        const char *review = "+ added\n  kept\n- removed\n";

        load(file, review, 2);
        axio_review_lines(file,(const uint8_t *)"+ -",3);
        expect(tinted(file, 0), "an added line should be tinted in review");
        expect(!tinted(file, 9), "an unchanged line was tinted in review");
        expect(tinted(file, 16), "a removed line should be tinted in review");

        expect(textView(file).enclosingScrollView.rulersVisible,"missing review gutter");
        expect([reviewLabel('+'|0x80) isEqualToString:@"+ EOF"] &&
               [reviewLabel('-') isEqualToString:@"−"] && !reviewLabel(' ').length, "wrong gutter labels");
        load(file,"old\r\nnew\r\n+ literal\r\n雪",2);
        const uint8_t marks[]={'-', '+', ' ', '+'|0x80};
        axio_review_lines(file,marks,sizeof(marks));
        expect(tinted(file,0) && tinted(file,5) && !tinted(file,10) && tinted(file,21),
            "CRLF review colours must follow the supplied lines");
        expect(axio_find(file,"+",1,0,&hit,(AxioMatch){0})==1,"Find picked up a gutter marker");
        axio_select_output(file);
        board=[NSPasteboard pasteboardWithUniqueName];
        copied=[textView(file) writeSelectionToPasteboard:board types:textView(file).writablePasteboardTypes];
        clip=[board stringForType:NSPasteboardTypeString];
        [board releaseGlobally];
        expect(copied && [clip isEqualToString:@"old\r\nnew\r\n+ literal\r\n雪"],
            "review copy included markers or changed the source");
        axio_text_scale(file,1.5);
        expect(tinted(file,0) && !tinted(file,10), "zoom lost review tint");
        axio_text_scale(file,1.0);

        // Returning to the editor must not inherit the first line's tint.
        load(file, "added\nkept\n", 1);
        expect(!textView(file).reviewMarks, "review gutter leaked into editor");
        expect(tintedCharacters(file) == 0, "review tint leaked into the editor");
        expect(textView(file).typingAttributes[NSBackgroundColorAttributeName] == nil,
            "new text would be typed with the review tint");
        AxioTextView *text = textView(file);
        [text insertText:@"typed " replacementRange:NSMakeRange(0, 0)];
        expect(tintedCharacters(file) == 0, "typed text picked up the review tint");

        load(file, review, 2);
        axio_review_lines(file,(const uint8_t *)"+ -",3);
        expect(tintedCharacters(file) == strlen("+ added") + strlen("- removed"),
            "a second review tinted lines that did not change");
        load(file, "", 3);
        expect(tintedCharacters(file) == 0, "review tint leaked into another editor mode");
        for (int mode=1; mode<=2; mode++) {
            load(file, "+ Cafe\u0301 🐚\n- CAFÉ 🐚", mode);
            size_t index=0;
            const char *query = "café";
            expect(axio_find(file,query,strlen(query),0,&index,(AxioMatch){0})==2 && index==1,
                "find must compare canonically equivalent Unicode in editor and review");
            expect(text.selectedRange.length==5, "a combining mark was left behind");
            axio_find(file,query,strlen(query),1,&index,(AxioMatch){0});
            expect(index==2 && text.selectedRange.length==4,"next did not reach uppercase match");
            size_t start=0,end=0;
            expect(axio_selection(file,&start,&end), "Find needs a selection in edit and review modes");
            const char *source=text.string.UTF8String;
            NSRange chosen=text.selectedRange;
            expect(end-start==strlen("CAFÉ") && axio_find(file,source+start,end-start,2,&index,(AxioMatch){0})==2 &&
                   index==2 && NSEqualRanges(text.selectedRange,chosen),
                   "searching selected text must keep the current Unicode occurrence");
            axio_find(file,query,strlen(query),1,&index,(AxioMatch){0});
            expect(index==1, "next did not wrap");
            axio_find(file,query,strlen(query),-1,&index,(AxioMatch){0});
            expect(index==2, "previous did not wrap");
            NSRange selection=text.selectedRange;
            expect(axio_find(file,"absent",6,0,&index,(AxioMatch){0})==0 && index==0 &&
                NSEqualRanges(text.selectedRange,selection), "no match changed the selection");
            expect(axio_find(file,"🐚",4,0,&index,(AxioMatch){0})==2 && text.selectedRange.length==2,
                "non-BMP match split");
            expect(text.editable==(mode==1), "find changed permissions");
        }
        load(file,"🇧🇦🇦🇦",1);
        expect(axio_find(file,"🇦🇦",strlen("🇦🇦"),0,&hit,(AxioMatch){0})==1 && text.selectedRange.location==4,
               "a partial flag masked the whole flag that follows it");
        AxioMatch both={.matchCase=true,.wholeWord=true};
        load(file, "Cafe\u0301 cafe\u0301 café CAFÉ ☀️café 𠮷café café𝑥", 1);
        expect(axio_find(file,"café",5,0,&hit,both)==3 && hit==1 && text.selectedRange.length==5,
               "respect case, normalization and Unicode word edges together");
        text.selectedRange=NSMakeRange(0,5);
        expect(axio_replace(file,"café",5,"tea",3,false,both)==0,"case-mismatched selection");
        expect(axio_replace(file,"café",5,"tea",3,true,both)==3 &&
               [text.string isEqualToString:@"Cafe\u0301 tea tea CAFÉ ☀️tea 𠮷café café𝑥"], "filter replaced too much");
        load(file,"ba.a.a i++ ++j",1);
        expect(axio_find(file,"a.a",3,0,&hit,both)==1 && text.selectedRange.location==3,
               "rejected hit masked an overlapping word");
        expect(axio_find(file,"++",2,0,&hit,both)==2,"word edges must allow punctuation");
        load(file,"a aa aa",1);
        NSMutableData *fill=[NSMutableData dataWithLength:600000];
        memset(fill.mutableBytes,'x',fill.length);
        expect(axio_replace(file,"a",1,fill.bytes,fill.length,true,(AxioMatch){0})==-2,"limit in bytes");
        expect(axio_replace(file,"a",1,fill.bytes,fill.length,true,both)==1,"count only accepted hits");
        // A clipboard of its own, so the user's stays as it is.
        board=[NSPasteboard pasteboardWithUniqueName];
        NSData *picture=[@"picture" dataUsingEncoding:NSUTF8StringEncoding];
        BOOL (^pastes)(NSArray *)=^(NSArray *items) {
            [board clearContents];
            expect([board writeObjects:items],"fill the clipboard");
            BOOL taken=[text pastePictures:board];
            expect(axio_take_picture(file)==taken && !axio_take_picture(file),"one paste is taken once");
            return taken;
        };
        NSPasteboardItem *(^item)(NSDictionary *)=^(NSDictionary *kinds) {
            NSPasteboardItem *made=[[NSPasteboardItem alloc] init];
            for (NSString *kind in kinds) {
                if ([kinds[kind] isKindOfClass:NSData.class]) [made setData:kinds[kind] forType:kind];
                else [made setString:kinds[kind] forType:kind];
            }
            return made;
        };
        NSString *url=NSPasteboardTypeFileURL, *words=NSPasteboardTypeString;
        for (NSNumber *mode in @[@3,@0]) {
            load(file,"draft",mode.intValue);
            expect(pastes(@[item(@{NSPasteboardTypePNG:picture})]),"a picture");
            expect(pastes(@[item(@{NSPasteboardTypeTIFF:picture})]),"a picture from an older app");
            expect(!pastes(@[item(@{NSPasteboardTypePNG:picture,words:@"tide"})]),"text goes first");
            expect(!pastes(@[item(@{words:@"tide"})]),"plain text");
            expect(pastes(@[item(@{url:@"file:///tmp/low%20tide.png",words:@"low tide.png"})]),"a copied file");
            expect(!pastes(@[item(@{url:@"file:///tmp/tide.png"}),item(@{url:@"file:///tmp/tide.txt"})]),
                "a file that is no picture");
            expect([text.string isEqualToString:@"draft"],"the draft must stay as it is");
        }
        for (NSNumber *mode in @[@1,@9,@12]) {
            load(file,"file",mode.intValue);
            expect(!pastes(@[item(@{NSPasteboardTypePNG:picture})]),"only a draft takes pictures");
        }
        [board releaseGlobally];
        axio_text_release(file);
        puts("TextViewReview passed");
    }
}
