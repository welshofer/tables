#import <JavaScriptCore/JavaScriptCore.h>
#include <stdlib.h>
#include <string.h>

typedef const char *(*TablesCall)(void *, const char *, const char *, bool *);
typedef bool (*TablesStop)(void *);
extern void JSContextGroupSetExecutionTimeLimit(JSContextGroupRef, double,
                                               bool (*)(JSContextRef, void *), void *);
extern void JSContextGroupClearExecutionTimeLimit(JSContextGroupRef);

struct TablesRun { TablesStop stop; void *state; };
static bool tables_should_stop(JSContextRef context, void *data) {
    struct TablesRun *run = data;
    if (run->stop(run->state)) return true;
    // A declined deadline must be armed again.
    JSContextGroupSetExecutionTimeLimit(JSContextGetGroup(context), 0.02, tables_should_stop, data);
    return false;
}

char *tables_script_run(const char *setup, const char *source, TablesCall call,
                       void *state, unsigned *line, TablesStop stop) {
    @autoreleasepool {
        JSContext *context = [JSContext new];
        struct TablesRun run = {stop, state};
        JSContextGroupRef group = JSContextGetGroup(context.JSGlobalContextRef);
        JSContextGroupSetExecutionTimeLimit(group, 0.02, tables_should_stop, &run);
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
        if (!error) {
            JSContextGroupClearExecutionTimeLimit(group);
            return NULL;
        }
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
        char *reply = strdup(text.UTF8String ?: "The script stopped.");
        JSContextGroupClearExecutionTimeLimit(group);
        return reply;
    }
}
