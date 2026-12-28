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
