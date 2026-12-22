#pragma once
#import <AppKit/AppKit.h>

// Buffer contents are already decoded by Rust. A leading U+FEFF is part
// of that text. Treating it as an encoding signature shifts every offset.
static inline NSString *axioBufferText(const char *bytes, size_t length) {
    NSString *text=[[NSString alloc] initWithBytes:bytes length:length encoding:NSUTF8StringEncoding];
    if (length>=3 && !memcmp(bytes,"\xEF\xBB\xBF",3) && text &&
        [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding]==length-3)
        return [@"\uFEFF" stringByAppendingString:text];
    return text;
}

// ABI shared with find::Options. Other search surfaces use the zero value.
typedef struct { bool matchCase, wholeWord; } AxioMatch;

static inline BOOL wordAt(NSString *source, NSUInteger index) {
    // Inspect the base of a grapheme, including supplementary-plane letters.
    NSUInteger at=[source rangeOfComposedCharacterSequenceAtIndex:index].location;
    unichar unit=[source characterAtIndex:at];
    if (unit<128) return unit=='_' || (unit>='0' && unit<='9') ||
        (unit>='a' && unit<='z') || (unit>='A' && unit<='Z');
    UTF32Char scalar=unit;
    if (CFStringIsSurrogateHighCharacter(unit) && at+1<source.length) {
        unichar low=[source characterAtIndex:at+1];
        if (CFStringIsSurrogateLowCharacter(low))
            scalar=CFStringGetLongCharacterForSurrogatePair(unit,low);
    }
    return [NSCharacterSet.alphanumericCharacterSet longCharacterIsMember:scalar];
}

static inline BOOL insideWord(NSString *source, NSUInteger edge) {
    return edge>0 && edge<source.length && wordAt(source,edge-1) && wordAt(source,edge);
}

// Find and Replace must agree about case, canonical equivalents and partial
// graphemes. All offsets refer to the original string, never replacement text.
static inline NSRange nextMatch(NSString *source, NSString *query, NSUInteger at, AxioMatch options) {
    NSStringCompareOptions flags=options.matchCase?0:NSCaseInsensitiveSearch;
    while (at<source.length && query.length) {
        NSRange hit=[source rangeOfString:query options:flags range:NSMakeRange(at,source.length-at)];
        if (hit.location==NSNotFound || !hit.length) break;
        NSRange whole=[source rangeOfComposedCharacterSequencesForRange:hit];
        if (NSEqualRanges(whole,hit) && (!options.wholeWord ||
            (!insideWord(source,hit.location) && !insideWord(source,NSMaxRange(hit))))) return hit;
        // The next valid hit can overlap a rejected one, as in ba.a.a for a.a.
        at=NSMaxRange([source rangeOfComposedCharacterSequenceAtIndex:hit.location]);
        while (options.wholeWord && insideWord(source,at))
            at=NSMaxRange([source rangeOfComposedCharacterSequenceAtIndex:at]);
    }
    return NSMakeRange(NSNotFound,0);
}
