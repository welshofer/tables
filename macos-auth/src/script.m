#import <JavaScriptCore/JavaScriptCore.h>
#include <stdlib.h>
#include <string.h>

typedef const char *(*TablesCall)(void *, const char *, const char *, bool *);

char *tables_script_run(const char *setup, const char *source, TablesCall call,
                       void *state, unsigned *line) {
    @autoreleasepool {
        JSContext *context = [JSContext new];
        context[@"__tablesCall"] = ^NSString *(NSString *name, NSString *json) {
            bool failed = false;
            const char *reply = call(state, name.UTF8String ?: "", json.UTF8String ?: "", &failed);
            NSString *text = [NSString stringWithUTF8String:reply];
            if (failed) {
                JSContext *current = JSContext.currentContext;
                current.exception = [JSValue valueWithNewErrorFromMessage:text inContext:current];
                return nil;
            }
            return text;
        };
        [context evaluateScript:[NSString stringWithUTF8String:setup]
                  withSourceURL:[NSURL URLWithString:@"tables-script://setup"]];
        if (!context.exception) {
            [context evaluateScript:[NSString stringWithUTF8String:source]
                      withSourceURL:[NSURL URLWithString:@"tables-script://user"]];
        }
        JSValue *error = context.exception;
        if (!error) return NULL;
        *line = error[@"line"].toUInt32;
        // Tool errors begin in the helpers. Report the first frame in the person's script.
        for (NSString *frame in [error[@"stack"].toString componentsSeparatedByString:@"\n"]) {
            NSRange at = [frame rangeOfString:@"@tables-script://user:"];
            if (at.location != NSNotFound) {
                *line = MAX(1, [[frame substringFromIndex:NSMaxRange(at)] intValue]);
                break;
            }
        }
        JSValue *message = error[@"message"];
        NSString *text = message.isUndefined ? error.toString : message.toString;
        return strdup(text.UTF8String ?: "The script stopped.");
    }
}
