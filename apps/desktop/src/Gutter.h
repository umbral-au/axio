#import <AppKit/AppKit.h>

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
