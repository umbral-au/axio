#import "../src/TextView.m"

void axio_text_changed(void *context, bool edited) {}
bool axio_names_picture(const char *path) { return strstr(path,".png")!=NULL; }

@interface QuitTrial : NSObject <NSApplicationDelegate, NSWindowDelegate>
@property(nonatomic) int requests;
@property(nonatomic) BOOL allow;
@end
@implementation QuitTrial
- (BOOL)windowShouldClose:(NSWindow *)window {
    self.requests++;
    return self.allow;
}
@end

static void check(BOOL condition, const char *reason) {
    if (!condition) {
        fprintf(stderr, "Quit trial: %s\n", reason);
        exit(1);
    }
}

static void drain(void) {
    [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.1]];
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        QuitTrial *trial = [QuitTrial new];
        NSApp.delegate = trial;
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,500,300)
            styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        window.delegate = trial;
        void *chat = axio_text_create(NULL);
        [window.contentView addSubview:(__bridge NSView *)chat];
        axio_text_set(chat, "unsent", 6, 3, "Agent prompt", strlen("Agent prompt"), 6, "draft");
        check([NSApp.delegate respondsToSelector:@selector(applicationShouldTerminate:)],
              "system Quit skips the workspace close check");
        [NSApp terminate:nil];
        drain();
        check(trial.requests == 1, "did not ask the workspace before quitting");
        check([textView(chat).string isEqualToString:@"unsent"], "cancel lost unsent work");
        trial.allow = YES;
        check([NSApp.delegate applicationShouldTerminate:NSApp] == NSTerminateNow,
              "clean workspace cancelled system shutdown");
        check(trial.requests == 2, "did not retry the workspace check");
        window.delegate = nil;
        check([NSApp.delegate applicationShouldTerminate:NSApp] == NSTerminateNow,
              "window teardown blocked the approved quit");
        check(trial.requests == 2, "prompt repeated during window teardown");
        axio_text_release(chat);
        puts("System Quit passed.");
    }
}
