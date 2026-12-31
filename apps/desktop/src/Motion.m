#import <AppKit/AppKit.h>

// "Reduce motion" in the accessibility settings of macOS.
bool axio_less_movement(void) {
    return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}
