#import <Foundation/Foundation.h>
#include <errno.h>

// Writes the file whole or not at all, and returns an errno. Foundation may keep an unfinished file
// beside one that someone chose, even in a sandbox, where the app itself may not.
int tables_file_write(const char *path, const void *bytes, size_t length) {
    @autoreleasepool {
        NSData *data = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        NSError *error = nil;
        if ([data writeToURL:url options:NSDataWritingAtomic error:&error]) return 0;
        NSError *cause = error.userInfo[NSUnderlyingErrorKey] ?: error;
        return [cause.domain isEqual:NSPOSIXErrorDomain] && cause.code ? (int)cause.code : EIO;
    }
}
