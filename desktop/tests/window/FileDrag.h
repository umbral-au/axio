// Private drag data. No access to the system clipboard or Finder.
@interface AxioTestFileDrag : NSObject
@property(nonatomic, strong) NSPasteboard *draggingPasteboard;
@property(nonatomic) NSDragOperation draggingSourceOperationMask;
@end
@implementation AxioTestFileDrag
- (NSInteger)draggingSequenceNumber { return 88; }
@end

static BOOL trialFileDrop(NSTextView *text, NSArray<NSString *> *urls, NSDragOperation mask) {
    AxioTestFileDrag *drag=[AxioTestFileDrag new];
    drag.draggingSourceOperationMask=mask;
    NSPasteboard *board=NSPasteboard.pasteboardWithUniqueName;
    drag.draggingPasteboard=board;
    NSMutableArray *items=[NSMutableArray array];
    for (NSString *url in urls) {
        NSPasteboardItem *item=[NSPasteboardItem new];
        [item setString:url forType:NSPasteboardTypeFileURL];
        [item setString:@"raw path must not be pasted" forType:NSPasteboardTypeString];
        [items addObject:item];
    }
    BOOL ok=[board writeObjects:items] &&
        [text draggingEntered:(id)drag]==NSDragOperationCopy &&
        [text draggingUpdated:(id)drag]==NSDragOperationCopy &&
        [text prepareForDragOperation:(id)drag] &&
        [text performDragOperation:(id)drag];
    [board releaseGlobally];
    return ok;
}
