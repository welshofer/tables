#import <AppKit/AppKit.h>

void tables_spelling_check(const char *utf8,
                          void (*reply)(void *, NSUInteger, NSUInteger),
                          void *state) {
    @autoreleasepool {
        if (![NSThread isMainThread]) return;
        NSString *text = [[NSString alloc] initWithUTF8String:utf8];
        NSSpellChecker *checker = [NSSpellChecker sharedSpellChecker];
        NSUInteger start = 0;
        while (start < text.length) {
            NSRange range = [checker checkSpellingOfString:text startingAt:start
                language:nil wrap:NO inSpellDocumentWithTag:0 wordCount:NULL];
            if (range.location == NSNotFound || !range.length ||
                NSMaxRange(range) > text.length) break;
            reply(state, range.location, NSMaxRange(range));
            start = NSMaxRange(range);
        }
    }
}
