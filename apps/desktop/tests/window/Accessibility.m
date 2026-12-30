#import <AppKit/AppKit.h>

// Query only the fixture process's own content view. This requests the
// same tree as an accessibility client without enabling a system service.
void axio_trial_request_tree(void) {
    for (NSWindow *window in NSApp.windows)
        (void)window.contentView.accessibilityChildren;
}

// Offers Command and the period to the fixture's own window, as AppKit does
// before it asks the menu. Returns whether the window took the key. Nothing is
// posted to the system.
bool axio_trial_shortcut(bool repeats) {
    bool took = false;
    for (NSWindow *window in NSApp.windows) {
        NSEvent *key = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
            modifierFlags:NSEventModifierFlagCommand timestamp:NSProcessInfo.processInfo.systemUptime
            windowNumber:window.windowNumber context:nil characters:@"."
            charactersIgnoringModifiers:@"." isARepeat:repeats keyCode:47];
        took |= [window performKeyEquivalent:key];
    }
    return took;
}
