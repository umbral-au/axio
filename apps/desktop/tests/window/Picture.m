// Pictures of the app's own window for `six_views.rs`. The toolkit draws with
// Metal, which AppKit cannot draw again into a picture. So the picture is what
// the window server shows of this one window. The native text views are also
// drawn on their own, to see whether they are in that picture.
#import <AppKit/AppKit.h>
#import <dlfcn.h>

static NSWindow *largest(void) {
    NSWindow *found = nil;
    for (NSWindow *window in NSApp.windows) {
        NSSize size = window.frame.size, best = found.frame.size;
        if (!found || size.width * size.height > best.width * best.height) found = window;
    }
    return found;
}

static CGContextRef sheet(size_t wide, size_t high) {
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef made = CGBitmapContextCreate(NULL, wide, high, 8, wide * 4, space,
                                              (uint32_t)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(space);
    if (made) CGContextClearRect(made, CGRectMake(0, 0, wide, high));
    return made;
}

static CGContextRef drawn(CGImageRef image) {
    size_t wide = CGImageGetWidth(image), high = CGImageGetHeight(image);
    CGContextRef made = sheet(wide, high);
    if (made) CGContextDrawImage(made, CGRectMake(0, 0, wide, high), image);
    return made;
}

static bool saved(CGContextRef from, NSString *path) {
    CGImageRef image = CGBitmapContextCreateImage(from);
    if (!image) return false;
    NSBitmapImageRep *picture = [[NSBitmapImageRep alloc] initWithCGImage:image];
    CGImageRelease(image);
    NSData *data = [picture representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    return [data writeToFile:path atomically:YES];
}

// The app is dark, so its letters are what is bright.
static bool bright(CGContextRef from, size_t x, size_t y, int least) {
    const uint8_t *at = (const uint8_t *)CGBitmapContextGetData(from)
        + y * CGBitmapContextGetBytesPerRow(from) + x * 4;
    return (at[0] * 30 + at[1] * 59 + at[2] * 11) / 100 > least;
}

static size_t letters(CGContextRef from) {
    size_t count = 0;
    for (size_t y = 0; y < CGBitmapContextGetHeight(from); y++)
        for (size_t x = 0; x < CGBitmapContextGetWidth(from); x++)
            count += bright(from, x, y, 110);
    return count;
}

static bool near(CGContextRef from, size_t x, size_t y) {
    size_t wide = CGBitmapContextGetWidth(from), high = CGBitmapContextGetHeight(from);
    for (size_t row = y ? y - 1 : 0; row <= y + 1 && row < high; row++)
        for (size_t column = x ? x - 1 : 0; column <= x + 1 && column < wide; column++)
            if (bright(from, column, row, 70)) return true;
    return false;
}

static void text_views(NSView *in, NSMutableArray<NSScrollView *> *found) {
    if (in.hidden || in.alphaValue < 0.01) return;
    if ([in isKindOfClass:NSScrollView.class]) {
        if (!NSIsEmptyRect(in.visibleRect)) [found addObject:(NSScrollView *)in];
        return;
    }
    for (NSView *view in in.subviews) text_views(view, found);
}

// Asks AppKit itself for the front, if the toolkit's own way did not do it.
void axio_picture_show(void) {
    [NSApp unhide:nil];
    [NSApp activateIgnoringOtherApps:YES];
    [largest() makeKeyAndOrderFront:nil];
    [largest() orderFrontRegardless];
}

// Says what the picture will be of, and moves the pointer off the window.
uint32_t axio_picture_window(void) {
    NSWindow *window = largest();
    NSRect frame = window.frame, screen = NSScreen.mainScreen.frame;
    CGWarpMouseCursorPosition(CGPointMake(NSMaxX(screen) - 2, NSMidY(screen)));
    fprintf(stderr, "  screen %.0f x %.0f, window %.0f x %.0f at %.0f,%.0f, scale %.0f, number %ld, "
            "on screen %d, not covered %d, has the keyboard %d, app in front %d\n",
            screen.size.width, screen.size.height, frame.size.width, frame.size.height,
            frame.origin.x, frame.origin.y, window.backingScaleFactor, (long)window.windowNumber,
            window.visible, (window.occlusionState & NSWindowOcclusionStateVisible) != 0,
            window.keyWindow, NSApp.active);
    return window.windowNumber > 0 ? (uint32_t)window.windowNumber : 0;
}

// Scrolls the conversation up, as somebody does who reads something again.
void axio_picture_scroll(void *view, double up) {
    NSScrollView *scroll = (__bridge NSScrollView *)view;
    NSClipView *clip = scroll.contentView;
    CGFloat top = NSMinY(clip.bounds);
    [clip scrollToPoint:NSMakePoint(NSMinX(clip.bounds), MAX(0, top - up))];
    [scroll reflectScrolledClipView:clip];
    fprintf(stderr, "  conversation %.0f high in a view of %.0f, scrolled from %.0f to %.0f\n",
            NSHeight(scroll.documentView.frame), NSHeight(clip.bounds), top, NSMinY(clip.bounds));
}

// Whether a picture of the screen needs no question. This asks nobody.
bool axio_picture_allowed(void) {
    return CGPreflightScreenCaptureAccess();
}

// An app may picture its own window without a permission. The SDK hides this
// call from new programs, so it is looked up while running.
bool axio_picture_take(const char *path) {
    typedef CGImageRef (*Shot)(CGRect, uint32_t, uint32_t, uint32_t);
    Shot shot = (Shot)dlsym(RTLD_DEFAULT, "CGWindowListCreateImage");
    NSWindow *window = largest();
    if (!shot || window.windowNumber <= 0) {
        fprintf(stderr, "  no picture: %s\n", shot ? "no window" : "this macOS lacks the call");
        return false;
    }
    // This window only, without its shadow, in the screen's own pixels.
    CGImageRef image = shot(CGRectNull, 1 << 3, (uint32_t)window.windowNumber, 1 << 0 | 1 << 3);
    if (!image) {
        fprintf(stderr, "  no picture: the window server gave none\n");
        return false;
    }
    CGContextRef whole = drawn(image);
    CGImageRelease(image);
    if (!whole) return false;
    size_t count = letters(whole);
    bool kept = saved(whole, @(path));
    fprintf(stderr, "  picture %zu x %zu, %zu bright pixels, %s\n", CGBitmapContextGetWidth(whole),
            CGBitmapContextGetHeight(whole), count, kept ? "saved" : "NOT saved");
    CGContextRelease(whole);
    return kept && count > 500;
}

// Draws each native text view below `root` on its own and looks for its letters
// in the picture at `path`. Returns the lowest share in percent, or -1 if none
// of them has text. Views that are missing are put on top in a second picture,
// unless `together` is empty.
static int check(NSView *root, double backing, NSString *path, NSString *parts, NSString *together) {
    NSData *data = [NSData dataWithContentsOfFile:path];
    NSBitmapImageRep *picture = data ? [NSBitmapImageRep imageRepWithData:data] : nil;
    NSSize size = root.bounds.size;
    CGContextRef whole = picture.CGImage
        ? drawn(picture.CGImage)
        : sheet((size_t)(size.width * backing), (size_t)(size.height * backing));
    if (!whole) return -1;
    size_t wide = CGBitmapContextGetWidth(whole), high = CGBitmapContextGetHeight(whole);
    double scale = wide / size.width;
    CGContextRef both = sheet(wide, high);
    CGImageRef below = CGBitmapContextCreateImage(whole);
    CGContextDrawImage(both, CGRectMake(0, 0, wide, high), below);
    CGImageRelease(below);

    NSMutableArray<NSScrollView *> *views = [NSMutableArray array];
    text_views(root, views);
    int lowest = -1, number = 0;
    for (NSScrollView *view in views) {
        number++;
        NSBitmapImageRep *own = [view bitmapImageRepForCachingDisplayInRect:view.bounds];
        if (!own) continue;
        [view cacheDisplayInRect:view.bounds toBitmapImageRep:own];
        NSRect at = [view convertRect:view.bounds toView:root];
        // A view can count what lies outside its own edges as visible.
        NSRect seen = [view convertRect:NSIntersectionRect(view.visibleRect, view.bounds) toView:root];
        CGRect place = CGRectMake(at.origin.x * scale, at.origin.y * scale,
                                  at.size.width * scale, at.size.height * scale);
        CGContextRef part = sheet(wide, high);
        CGContextClipToRect(part, CGRectMake(seen.origin.x * scale, seen.origin.y * scale,
                                             seen.size.width * scale, seen.size.height * scale));
        CGContextDrawImage(part, place, own.CGImage);
        size_t count = 0, found = 0;
        for (size_t y = 0; y < high; y++)
            for (size_t x = 0; x < wide; x++)
                if (bright(part, x, y, 110)) {
                    count++;
                    found += near(whole, x, y);
                }
        int share = count ? (int)(found * 100 / count) : -1;
        fprintf(stderr, "  native view %d, %s, %.0f x %.0f at %.0f,%.0f: %zu bright pixels, "
                "%d %% of them in the picture\n", number, view.documentView.className.UTF8String,
                at.size.width, at.size.height, at.origin.x,
                size.height - NSMaxY(at), count, share);
        // A caret alone says nothing.
        if (count > 100) {
            saved(part, [NSString stringWithFormat:@"%@-%d.png", parts, number]);
            if (lowest < 0 || share < lowest) lowest = share;
            if (share < 60) {
                CGImageRef over = CGBitmapContextCreateImage(part);
                CGContextDrawImage(both, CGRectMake(0, 0, wide, high), over);
                CGImageRelease(over);
            }
        }
        CGContextRelease(part);
    }
    if (together.length && lowest >= 0 && lowest < 60) saved(both, together);
    CGContextRelease(both);
    CGContextRelease(whole);
    return lowest;
}

int axio_picture_check(const char *path, const char *parts, const char *together) {
    NSWindow *window = largest();
    // The view around the content has the size and the corner of the window.
    NSView *root = window.contentView.superview ?: window.contentView;
    return root ? check(root, window.backingScaleFactor, @(path), @(parts), @(together)) : -1;
}
