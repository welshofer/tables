#import <AppKit/AppKit.h>
#import <AuthenticationServices/AuthenticationServices.h>

// Only the status crosses threads. AppKit and the session are main-queue
// confined, including dismissal when the Rust listener exits or times out.
@interface TablesAuth : NSObject <ASWebAuthenticationPresentationContextProviding>
@property (atomic) int status;
@property (nonatomic, strong) NSWindow *window;
@property (nonatomic, strong) ASWebAuthenticationSession *session;
@end

@implementation TablesAuth
- (ASPresentationAnchor)presentationAnchorForWebAuthenticationSession:(ASWebAuthenticationSession *)session {
    return self.window;
}

- (void)begin:(NSURL *)url {
    self.window = NSApp.keyWindow ?: NSApp.mainWindow;
    if (!self.window) {
        self.status = 2;
        return;
    }
    // Google redirects to a random loopback port. macOS doesn't match
    // loopback HTTP as an app scheme. Only the listener can grant access.
    __weak TablesAuth *owner = self;
    self.session = [[ASWebAuthenticationSession alloc]
        initWithURL:url callbackURLScheme:nil
        completionHandler:^(NSURL *callback, NSError *error) {
            (void)callback;
            BOOL cancelled = [error.domain isEqualToString:ASWebAuthenticationSessionErrorDomain]
                && error.code == ASWebAuthenticationSessionErrorCodeCanceledLogin;
            owner.status = cancelled ? 1 : 2;
        }];
    self.session.presentationContextProvider = self;
    self.session.prefersEphemeralWebBrowserSession = NO;
    if (![self.session start]) {
        self.status = 2;
    }
}
@end

void *tables_auth_start(const char *address) {
    @autoreleasepool {
        NSURL *url = [NSURL URLWithString:[NSString stringWithUTF8String:address]];
        if (![url.scheme isEqualToString:@"https"] || ![url.host isEqualToString:@"accounts.google.com"]) {
            return NULL;
        }
        TablesAuth *owner = [TablesAuth new];
        dispatch_async(dispatch_get_main_queue(), ^{ [owner begin:url]; });
        return (__bridge_retained void *)owner;
    }
}

int tables_auth_status(void *ptr) {
    return ((__bridge TablesAuth *)ptr).status;
}

void tables_auth_finish(void *ptr) {
    TablesAuth *owner = (__bridge_transfer TablesAuth *)ptr;
    dispatch_async(dispatch_get_main_queue(), ^{
        [owner.session cancel];
        owner.session = nil;
        owner.window = nil;
    });
}
