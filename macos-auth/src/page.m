// Reads what a web page or a PDF says. WebKit loads the page as Safari would, so it also opens where
// a plain download is refused. The page's own scripts never run, and nothing of it is kept.
#import <AppKit/AppKit.h>
#import <PDFKit/PDFKit.h>
#import <WebKit/WebKit.h>

static const NSUInteger MOST = 4 * 1024 * 1024;

@interface TablesPage : NSObject <WKNavigationDelegate>
@property(nonatomic, strong) WKWebView *view;
@property(nonatomic, copy) void (^done)(NSString *);
@end

@implementation TablesPage
- (void)end:(NSString *)text {
    void (^done)(NSString *) = self.done;
    self.done = nil;
    self.view.navigationDelegate = nil;
    [self.view stopLoading];
    self.view = nil;
    if (done) done(text);
}
- (void)webView:(WKWebView *)view didFinishNavigation:(WKNavigation *)navigation {
    [view evaluateJavaScript:@"(document.title || '') + '\\n' + (document.body ? document.body.innerText : '')"
           completionHandler:^(id text, __unused NSError *error) {
               [self end:[text isKindOfClass:NSString.class] ? text : nil];
           }];
}
- (void)webView:(WKWebView *)view didFailNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    [self end:nil];
}
- (void)webView:(WKWebView *)view
    didFailProvisionalNavigation:(WKNavigation *)navigation
                       withError:(NSError *)error {
    [self end:nil];
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)view {
    [self end:nil];
}
- (void)webView:(WKWebView *)view
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    NSString *scheme = action.request.URL.scheme.lowercaseString;
    BOOL frame = !action.targetFrame.isMainFrame;
    decide([scheme isEqual:@"https"] || (frame && [scheme isEqual:@"about"])
               ? WKNavigationActionPolicyAllow
               : WKNavigationActionPolicyCancel);
}
- (void)webView:(WKWebView *)view
    decidePolicyForNavigationResponse:(WKNavigationResponse *)response
                      decisionHandler:(void (^)(WKNavigationResponsePolicy))decide {
    decide(response.canShowMIMEType ? WKNavigationResponsePolicyAllow : WKNavigationResponsePolicyCancel);
}
@end

static char *copied(NSString *text) {
    if (!text.length) return NULL;
    if (text.length > MOST) text = [text substringToIndex:MOST];
    const char *utf8 = text.UTF8String;
    return utf8 ? strdup(utf8) : NULL;
}

// Waits for the page, so it can't be called where the window is drawn.
char *tables_page_text(const char *address, double seconds) {
    if (NSThread.isMainThread) return NULL;
    @autoreleasepool {
        NSURL *url = [NSURL URLWithString:@(address)];
        if (!url) return NULL;
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        __block NSString *found = nil;
        __block TablesPage *page = nil;
        dispatch_async(dispatch_get_main_queue(), ^{
            WKWebViewConfiguration *setup = [WKWebViewConfiguration new];
            setup.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
            setup.defaultWebpagePreferences.allowsContentJavaScript = NO;
            setup.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeAll;
            page = [TablesPage new];
            page.view = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 1100, 1400) configuration:setup];
            page.view.navigationDelegate = page;
            page.done = ^(NSString *text) {
                found = text;
                dispatch_semaphore_signal(ready);
            };
            [page.view loadRequest:[NSURLRequest requestWithURL:url
                                                    cachePolicy:NSURLRequestUseProtocolCachePolicy
                                                timeoutInterval:seconds]];
        });
        long late = dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(seconds * NSEC_PER_SEC)));
        char *text = late ? NULL : copied(found);
        dispatch_async(dispatch_get_main_queue(), ^{
            page.done = nil;
            [page end:nil];
            page = nil;
        });
        return text;
    }
}

char *tables_pdf_text(const uint8_t *bytes, size_t length) {
    @autoreleasepool {
        PDFDocument *pdf = [[PDFDocument alloc] initWithData:[NSData dataWithBytes:bytes length:length]];
        return copied(pdf.string);
    }
}
