#import <JavaScriptCore/JavaScriptCore.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <stdatomic.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <unistd.h>

static atomic_bool tables_interrupted = false;
static void tables_interrupt(int number) {
    (void)number;
    atomic_store_explicit(&tables_interrupted, true, memory_order_relaxed);
}

void *tables_script_interrupt_begin(void) {
    atomic_store_explicit(&tables_interrupted, false, memory_order_relaxed);
    struct sigaction *previous = malloc(sizeof(*previous));
    struct sigaction action = {0};
    action.sa_handler = tables_interrupt;
    sigemptyset(&action.sa_mask);
    if (!previous || sigaction(SIGINT, &action, previous) != 0) {
        free(previous);
        return NULL;
    }
    return previous;
}

bool tables_script_interrupted(void) {
    return atomic_load_explicit(&tables_interrupted, memory_order_relaxed);
}

void tables_script_interrupt_end(void *previous) {
    if (previous) {
        sigaction(SIGINT, previous, NULL);
        free(previous);
    }
}

int tables_script_stdout_write(const char *bytes, size_t length) {
    int flags = fcntl(STDOUT_FILENO, F_GETFL);
    if (flags < 0 || fcntl(STDOUT_FILENO, F_SETFL, flags | O_NONBLOCK) < 0) return -1;
    int result = 0;
    while (length) {
        if (tables_script_interrupted()) { result = -2; break; }
        ssize_t sent = write(STDOUT_FILENO, bytes, length);
        if (sent > 0) { bytes += sent; length -= sent; continue; }
        if (sent < 0 && errno == EINTR) continue;
        if (sent < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) {
            struct pollfd output = {STDOUT_FILENO, POLLOUT, 0};
            if (poll(&output, 1, 100) < 0 && errno != EINTR) { result = -1; break; }
            continue;
        }
        result = -1;
        break;
    }
    int error = errno;
    if (fcntl(STDOUT_FILENO, F_SETFL, flags) < 0 && result == 0) return -1;
    errno = error;
    return result;
}

typedef const char *(*TablesCall)(void *, const char *, const char *, bool *);
typedef bool (*TablesStop)(void *);
struct TablesRun { TablesStop stop; void *state; };

#ifdef TABLES_STORE
// Nothing public ends a script from inside. The app ends the process that it runs in instead.
static void tables_watch(__unused JSContext *context, __unused struct TablesRun *run) {}
static void tables_unwatch(__unused JSContext *context) {}
#else
extern void JSContextGroupSetExecutionTimeLimit(JSContextGroupRef, double,
                                               bool (*)(JSContextRef, void *), void *);
extern void JSContextGroupClearExecutionTimeLimit(JSContextGroupRef);

static bool tables_should_stop(JSContextRef context, void *data) {
    struct TablesRun *run = data;
    if (run->stop(run->state)) return true;
    // A declined deadline must be armed again.
    JSContextGroupSetExecutionTimeLimit(JSContextGetGroup(context), 0.02, tables_should_stop, data);
    return false;
}

static void tables_watch(JSContext *context, struct TablesRun *run) {
    JSContextGroupSetExecutionTimeLimit(JSContextGetGroup(context.JSGlobalContextRef), 0.02,
                                        tables_should_stop, run);
}

static void tables_unwatch(JSContext *context) {
    JSContextGroupClearExecutionTimeLimit(JSContextGetGroup(context.JSGlobalContextRef));
}
#endif

static bool tables_script_parses(JSContext *context, NSString *source) {
    JSStringRef text = JSStringCreateWithCFString((__bridge CFStringRef)source);
    const bool parses = JSCheckScriptSyntax(context.JSGlobalContextRef, text, NULL, 1, NULL);
    JSStringRelease(text);
    return parses;
}

// With `result`, it gets what the script returns, or else what its last statement comes to, as
// JSON. It stays NULL if that is nothing.
char *tables_script_run(const char *setup, const char *source, TablesCall call,
                       void *state, unsigned *line, TablesStop stop, char **result) {
    @autoreleasepool {
        JSContext *context = [JSContext new];
        struct TablesRun run = {stop, state};
        tables_watch(context, &run);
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
            NSString *text = [NSString stringWithUTF8String:source];
            if (result && !tables_script_parses(context, text)) {
                // Only a function can have a return. Its lines keep their numbers.
                NSString *function = [NSString stringWithFormat:@"(function () {%@\n})()", text];
                if (tables_script_parses(context, function)) text = function;
            }
            JSValue *value = [context evaluateScript:text
                                       withSourceURL:[NSURL URLWithString:@"tables-script://user"]];
            if (result && !context.exception && !value.isUndefined) {
                context[@"__tablesResult"] = value;
                value = [context evaluateScript:@"JSON.stringify(__tablesResult)"];
                if (value.isString) *result = strdup(value.toString.UTF8String);
                // The script is done. What has no JSON is just no result.
                context.exception = nil;
            }
        }
        JSValue *error = context.exception;
        if (!error) {
            tables_unwatch(context);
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
        tables_unwatch(context);
        return reply;
    }
}
