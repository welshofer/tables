#import <AppKit/AppKit.h>

bool tables_app_in_front(void) {
    return NSThread.isMainThread && NSApp.active;
}
