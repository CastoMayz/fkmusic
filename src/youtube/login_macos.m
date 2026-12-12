#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
#import <stdbool.h>
#import <stdint.h>

typedef bool (*FkValidateSessionFn)(const char *raw_json, void *ctx);

static NSString *const kMusicURLString = @"https://music.youtube.com";
static NSString *const kSignInURLString =
    @"https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmusic.youtube.com";
static NSString *const kSafariUserAgentSuffix = @"Version/17.6 Safari/605.1.15";
static NSString *const kPageConfigJS =
    @"(() => {"
     "  if (location.origin !== 'https://music.youtube.com') return null;"
     "  const get = key => window.ytcfg?.get?.(key) ?? window.yt?.config_?.[key];"
     "  return JSON.stringify({"
     "    logged_in: get('LOGGED_IN') === true,"
     "    visitor: get('VISITOR_DATA') ?? '',"
     "    account: String(get('SESSION_INDEX') ?? 0),"
     "    page_id: String(get('DELEGATED_SESSION_ID') ?? ''),"
     "    user_agent: navigator.userAgent || ''"
     "  });"
     "})()";

static void *kWebViewKVOContext = &kWebViewKVOContext;

static BOOL isMusicOrigin(NSURL * _Nullable url) {
    if (!url) {
        return NO;
    }
    NSString *scheme = url.scheme.lowercaseString;
    NSString *host = url.host.lowercaseString;
    return [scheme isEqualToString:@"https"]
        && [host isEqualToString:@"music.youtube.com"]
        && url.port == nil;
}

static BOOL isAllowedNavigationURL(NSURL * _Nullable url, BOOL isMainFrame) {
    if (!url) {
        return NO;
    }
    NSString *absolute = url.absoluteString;
    if ([absolute isEqualToString:@"about:blank"]) {
        return YES;
    }
    if (!isMainFrame && [absolute isEqualToString:@"about:srcdoc"]) {
        return YES;
    }
    return [url.scheme.lowercaseString isEqualToString:@"https"];
}

static BOOL isMusicCookieDomain(NSString * _Nullable domain) {
    if (!domain) {
        return NO;
    }
    NSString *lower = domain.lowercaseString;
    return [lower isEqualToString:@"music.youtube.com"]
        || [lower isEqualToString:@".music.youtube.com"]
        || [lower isEqualToString:@".youtube.com"]
        || [lower isEqualToString:@"youtube.com"];
}

static BOOL isCookieExpired(NSHTTPCookie *cookie) {
    return cookie.expiresDate != nil && [cookie.expiresDate timeIntervalSinceNow] <= 0.0;
}

static BOOL hasSavedMusicSessionCookie(NSArray<NSHTTPCookie *> *cookies) {
    for (NSHTTPCookie *cookie in cookies) {
        BOOL rootPath = cookie.path.length == 0 || [cookie.path isEqualToString:@"/"];
        if ([cookie.name isEqualToString:@"__Secure-3PAPISID"]
            && cookie.value.length > 0
            && rootPath
            && !isCookieExpired(cookie)
            && isMusicCookieDomain(cookie.domain)) {
            return YES;
        }
    }
    return NO;
}

static NSData * _Nullable serializeRawPayload(NSString *pageJson, NSArray<NSHTTPCookie *> *cookies) {
    NSMutableArray<NSDictionary *> *encodedCookies =
        [NSMutableArray arrayWithCapacity:cookies.count];
    for (NSHTTPCookie *cookie in cookies) {
        if (!cookie.name || !cookie.value || !cookie.domain) {
            continue;
        }
        [encodedCookies addObject:@{
            @"name": cookie.name,
            @"value": cookie.value,
            @"domain": cookie.domain,
            @"path": cookie.path ?: @"/",
            @"expired": @(isCookieExpired(cookie)),
        }];
    }
    NSDictionary *payload = @{
        @"page": pageJson,
        @"cookies": encodedCookies,
    };
    NSError *error = nil;
    NSData *data = [NSJSONSerialization dataWithJSONObject:payload options:0 error:&error];
    if (error || !data) {
        return nil;
    }
    return data;
}

static NSMenu *buildMainMenu(id target) {
    NSMenu *mainMenu = [[NSMenu alloc] initWithTitle:@""];

    NSMenuItem *appMenuItem = [[NSMenuItem alloc] initWithTitle:@"" action:nil keyEquivalent:@""];
    NSMenu *appMenu = [[NSMenu alloc] initWithTitle:@"fkmusic"];
    NSMenuItem *quitItem = [[NSMenuItem alloc] initWithTitle:@"Закрыть окно входа"
                                                      action:@selector(cancelClicked:)
                                               keyEquivalent:@"q"];
    quitItem.target = target;
    [appMenu addItem:quitItem];
    appMenuItem.submenu = appMenu;
    [mainMenu addItem:appMenuItem];

    NSMenuItem *editMenuItem = [[NSMenuItem alloc] initWithTitle:@"Edit" action:nil keyEquivalent:@""];
    NSMenu *editMenu = [[NSMenu alloc] initWithTitle:@"Правка"];
    [editMenu addItemWithTitle:@"Отменить" action:@selector(undo:) keyEquivalent:@"z"];
    NSMenuItem *redoItem = [editMenu addItemWithTitle:@"Повторить"
                                               action:@selector(redo:)
                                        keyEquivalent:@"z"];
    redoItem.keyEquivalentModifierMask = NSEventModifierFlagCommand | NSEventModifierFlagShift;
    [editMenu addItem:[NSMenuItem separatorItem]];
    [editMenu addItemWithTitle:@"Вырезать" action:@selector(cut:) keyEquivalent:@"x"];
    [editMenu addItemWithTitle:@"Копировать" action:@selector(copy:) keyEquivalent:@"c"];
    [editMenu addItemWithTitle:@"Вставить" action:@selector(paste:) keyEquivalent:@"v"];
    [editMenu addItemWithTitle:@"Выбрать всё" action:@selector(selectAll:) keyEquivalent:@"a"];
    editMenuItem.submenu = editMenu;
    [mainMenu addItem:editMenuItem];

    NSMenuItem *windowMenuItem = [[NSMenuItem alloc] initWithTitle:@"Window" action:nil keyEquivalent:@""];
    NSMenu *windowMenu = [[NSMenu alloc] initWithTitle:@"Окно"];
    NSMenuItem *reloadItem = [[NSMenuItem alloc] initWithTitle:@"Обновить"
                                                        action:@selector(reloadClicked:)
                                                 keyEquivalent:@"r"];
    reloadItem.target = target;
    [windowMenu addItem:reloadItem];
    NSMenuItem *closeItem = [[NSMenuItem alloc] initWithTitle:@"Закрыть"
                                                       action:@selector(cancelClicked:)
                                                keyEquivalent:@"w"];
    closeItem.target = target;
    [windowMenu addItem:closeItem];
    windowMenuItem.submenu = windowMenu;
    [mainMenu addItem:windowMenuItem];

    return mainMenu;
}

@interface FkYoutubeLoginController : NSObject <
    NSApplicationDelegate,
    NSWindowDelegate,
    WKNavigationDelegate,
    WKUIDelegate
>
@property (nonatomic, strong) NSUUID *storeUUID;
@property (nonatomic, assign) FkValidateSessionFn validateFn;
@property (nonatomic, assign) void *validateCtx;
@property (nonatomic, strong) NSWindow *window;
@property (nonatomic, strong) NSTextField *addressField;
@property (nonatomic, strong) NSTextField *statusLabel;
@property (nonatomic, strong) WKWebView *webView;
@property (nonatomic, strong) NSTimer *pollTimer;
@property (nonatomic, assign) BOOL checking;
@property (nonatomic, assign) BOOL stopped;
@property (nonatomic, assign) BOOL observingWebView;

@end

@implementation FkYoutubeLoginController

- (instancetype)initWithStoreUUID:(NSUUID *)storeUUID
                       validateFn:(FkValidateSessionFn)validateFn
                      validateCtx:(void *)validateCtx {
    self = [super init];
    if (self) {
        _storeUUID = storeUUID;
        _validateFn = validateFn;
        _validateCtx = validateCtx;
    }
    return self;
}

- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    NSApplication *app = [NSApplication sharedApplication];
    [app setActivationPolicy:NSApplicationActivationPolicyRegular];
    [app setMainMenu:buildMainMenu(self)];

    [self buildWindow];
    [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    if (@available(macOS 14.0, *)) {
        [app activate];
    } else {
        #pragma clang diagnostic push
        #pragma clang diagnostic ignored "-Wdeprecated-declarations"
        [app activateIgnoringOtherApps:YES];
        #pragma clang diagnostic pop
    }

    __weak typeof(self) weakSelf = self;
    [self.webView.configuration.websiteDataStore.httpCookieStore
        getAllCookies:^(NSArray<NSHTTPCookie *> *cookies) {
            __strong typeof(weakSelf) strongSelf = weakSelf;
            if (!strongSelf || strongSelf.stopped) {
                return;
            }
            NSString *initial =
                hasSavedMusicSessionCookie(cookies) ? kMusicURLString : kSignInURLString;
            NSURL *url = [NSURL URLWithString:initial];
            if (url) {
                [strongSelf.webView loadRequest:[NSURLRequest requestWithURL:url]];
            }
        }];
}

- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)sender {
    [self closeAndStop];
    return NSTerminateCancel;
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)sender {
    return NO;
}

- (void)windowWillClose:(NSNotification *)notification {
    [self closeAndStop];
}

- (void)buildWindow {
    NSRect frame = NSMakeRect(0.0, 0.0, 1050.0, 740.0);
    NSWindowStyleMask style = NSWindowStyleMaskTitled
        | NSWindowStyleMaskClosable
        | NSWindowStyleMaskMiniaturizable
        | NSWindowStyleMaskResizable;

    NSWindow *window = [[NSWindow alloc] initWithContentRect:frame
                                                   styleMask:style
                                                     backing:NSBackingStoreBuffered
                                                       defer:NO];
    window.title = @"Вход в YouTube Music — fkmusic";
    window.minSize = NSMakeSize(720.0, 520.0);
    window.releasedWhenClosed = NO;
    window.delegate = self;
    self.window = window;

    NSView *content = window.contentView;

    NSTextField *addressField = [NSTextField labelWithString:@""];
    addressField.translatesAutoresizingMaskIntoConstraints = NO;
    addressField.selectable = YES;
    addressField.lineBreakMode = NSLineBreakByTruncatingTail;
    addressField.font = [NSFont monospacedSystemFontOfSize:12.0 weight:NSFontWeightRegular];
    addressField.textColor = [NSColor secondaryLabelColor];
    [addressField setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow
                                           forOrientation:NSLayoutConstraintOrientationHorizontal];
    self.addressField = addressField;

    NSButton *reloadButton = [NSButton buttonWithTitle:@"Обновить"
                                                target:self
                                                action:@selector(reloadClicked:)];
    reloadButton.translatesAutoresizingMaskIntoConstraints = NO;
    reloadButton.bezelStyle = NSBezelStylePush;
    [reloadButton setContentHuggingPriority:NSLayoutPriorityRequired
                             forOrientation:NSLayoutConstraintOrientationHorizontal];
    [reloadButton setContentCompressionResistancePriority:NSLayoutPriorityRequired
                                           forOrientation:NSLayoutConstraintOrientationHorizontal];

    NSTextField *statusLabel =
        [NSTextField wrappingLabelWithString:@"Войди через Google — окно закроется автоматически после входа."];
    statusLabel.translatesAutoresizingMaskIntoConstraints = NO;
    statusLabel.font = [NSFont systemFontOfSize:13.0];
    statusLabel.maximumNumberOfLines = 2;
    [statusLabel setContentCompressionResistancePriority:NSLayoutPriorityDefaultLow
                                          forOrientation:NSLayoutConstraintOrientationHorizontal];
    self.statusLabel = statusLabel;

    NSButton *cancelButton = [NSButton buttonWithTitle:@"Отмена"
                                                target:self
                                                action:@selector(cancelClicked:)];
    cancelButton.translatesAutoresizingMaskIntoConstraints = NO;
    cancelButton.bezelStyle = NSBezelStylePush;
    [cancelButton setContentHuggingPriority:NSLayoutPriorityRequired
                             forOrientation:NSLayoutConstraintOrientationHorizontal];
    [cancelButton setContentCompressionResistancePriority:NSLayoutPriorityRequired
                                           forOrientation:NSLayoutConstraintOrientationHorizontal];

    NSBox *separator = [[NSBox alloc] initWithFrame:NSZeroRect];
    separator.translatesAutoresizingMaskIntoConstraints = NO;
    separator.boxType = NSBoxSeparator;

    WKWebViewConfiguration *config = [[WKWebViewConfiguration alloc] init];
    if (@available(macOS 14.0, *)) {
        config.websiteDataStore = [WKWebsiteDataStore dataStoreForIdentifier:self.storeUUID];
    } else {
        config.websiteDataStore = [WKWebsiteDataStore defaultDataStore];
    }
    config.applicationNameForUserAgent = kSafariUserAgentSuffix;

    WKWebView *webView = [[WKWebView alloc] initWithFrame:NSZeroRect configuration:config];
    webView.translatesAutoresizingMaskIntoConstraints = NO;
    webView.navigationDelegate = self;
    webView.UIDelegate = self;
    webView.allowsBackForwardNavigationGestures = YES;
    self.webView = webView;

    [webView addObserver:self forKeyPath:@"URL" options:0 context:kWebViewKVOContext];
    [webView addObserver:self forKeyPath:@"loading" options:0 context:kWebViewKVOContext];
    self.observingWebView = YES;

    [content addSubview:addressField];
    [content addSubview:reloadButton];
    [content addSubview:statusLabel];
    [content addSubview:cancelButton];
    [content addSubview:separator];
    [content addSubview:webView];

    NSLayoutConstraint *compactRow2 =
        [cancelButton.topAnchor constraintEqualToAnchor:reloadButton.bottomAnchor constant:8.0];
    compactRow2.priority = NSLayoutPriorityDefaultHigh;
    NSLayoutConstraint *compactSeparator =
        [separator.topAnchor constraintEqualToAnchor:cancelButton.bottomAnchor constant:10.0];
    compactSeparator.priority = NSLayoutPriorityDefaultHigh;

    [NSLayoutConstraint activateConstraints:@[
        // Top row: origin address + reload button
        [addressField.leadingAnchor constraintEqualToAnchor:content.leadingAnchor constant:14.0],
        [addressField.centerYAnchor constraintEqualToAnchor:reloadButton.centerYAnchor],
        [addressField.trailingAnchor constraintLessThanOrEqualToAnchor:reloadButton.leadingAnchor
                                                              constant:-10.0],

        [reloadButton.topAnchor constraintEqualToAnchor:content.topAnchor constant:10.0],
        [reloadButton.trailingAnchor constraintEqualToAnchor:content.trailingAnchor constant:-14.0],

        // Second row: status label + cancel
        compactRow2,
        [statusLabel.leadingAnchor constraintEqualToAnchor:content.leadingAnchor constant:14.0],
        [statusLabel.topAnchor constraintGreaterThanOrEqualToAnchor:reloadButton.bottomAnchor
                                                           constant:8.0],
        [statusLabel.centerYAnchor constraintEqualToAnchor:cancelButton.centerYAnchor],
        [statusLabel.trailingAnchor constraintLessThanOrEqualToAnchor:cancelButton.leadingAnchor
                                                             constant:-12.0],

        [cancelButton.topAnchor constraintGreaterThanOrEqualToAnchor:reloadButton.bottomAnchor
                                                            constant:8.0],
        [cancelButton.trailingAnchor constraintEqualToAnchor:content.trailingAnchor constant:-14.0],

        // Separator (expands cleanly if status label wraps onto two lines)
        compactSeparator,
        [separator.topAnchor constraintGreaterThanOrEqualToAnchor:cancelButton.bottomAnchor
                                                         constant:10.0],
        [separator.topAnchor constraintGreaterThanOrEqualToAnchor:statusLabel.bottomAnchor
                                                         constant:10.0],
        [separator.leadingAnchor constraintEqualToAnchor:content.leadingAnchor],
        [separator.trailingAnchor constraintEqualToAnchor:content.trailingAnchor],
        [separator.heightAnchor constraintEqualToConstant:1.0],

        // WebView
        [webView.topAnchor constraintEqualToAnchor:separator.bottomAnchor],
        [webView.leadingAnchor constraintEqualToAnchor:content.leadingAnchor],
        [webView.trailingAnchor constraintEqualToAnchor:content.trailingAnchor],
        [webView.bottomAnchor constraintEqualToAnchor:content.bottomAnchor],
    ]];

    self.pollTimer = [NSTimer scheduledTimerWithTimeInterval:0.6
                                                      target:self
                                                    selector:@selector(pollSession:)
                                                    userInfo:nil
                                                     repeats:YES];
}

- (void)updateNavigationState {
    if (self.stopped) {
        return;
    }
    NSURL *url = self.webView.URL;
    if (url.scheme.length > 0 && url.host.length > 0) {
        self.addressField.stringValue = [NSString stringWithFormat:@"%@://%@", url.scheme, url.host];
    } else {
        self.addressField.stringValue = @"";
    }
}

- (void)showFailure:(NSString *)message {
    self.checking = NO;
    self.statusLabel.stringValue = message;
    [self updateNavigationState];
}

- (void)reloadClicked:(id)sender {
    [self.webView reload];
}

- (void)cancelClicked:(id)sender {
    [self closeAndStop];
}

- (void)pollSession:(NSTimer *)timer {
    [self tryCompleteSession];
}

- (void)tryCompleteSession {
    if (self.stopped || self.checking || !isMusicOrigin(self.webView.URL) || self.webView.isLoading) {
        return;
    }
    self.checking = YES;

    __weak typeof(self) weakSelf = self;
    [self.webView evaluateJavaScript:kPageConfigJS
                   completionHandler:^(id _Nullable result, NSError * _Nullable error) {
                       __strong typeof(weakSelf) strongSelf = weakSelf;
                       if (!strongSelf || strongSelf.stopped) {
                           return;
                       }
                       if (error
                           || ![result isKindOfClass:[NSString class]]
                           || !isMusicOrigin(strongSelf.webView.URL)
                           || strongSelf.webView.isLoading) {
                           strongSelf.checking = NO;
                           return;
                       }
                       NSString *pageJson = (NSString *)result;
                       [strongSelf.webView.configuration.websiteDataStore.httpCookieStore
                           getAllCookies:^(NSArray<NSHTTPCookie *> *cookies) {
                               __strong typeof(weakSelf) innerSelf = weakSelf;
                               if (!innerSelf || innerSelf.stopped) {
                                   return;
                               }
                               if (!isMusicOrigin(innerSelf.webView.URL)
                                   || innerSelf.webView.isLoading) {
                                   innerSelf.checking = NO;
                                   return;
                               }
                               NSData *rawData = serializeRawPayload(pageJson, cookies);
                               if (!rawData) {
                                   innerSelf.checking = NO;
                                   return;
                               }
                               NSMutableData *nulTerminated = [rawData mutableCopy];
                               const char zero = '\0';
                               [nulTerminated appendBytes:&zero length:1];
                               bool accepted = innerSelf.validateFn(
                                   (const char *)nulTerminated.bytes,
                                   innerSelf.validateCtx
                               );
                               if (accepted) {
                                   innerSelf.statusLabel.stringValue =
                                       @"Вход выполнен, подключаем YouTube Music…";
                                   [innerSelf closeAndStop];
                               } else {
                                   innerSelf.checking = NO;
                               }
                           }];
                   }];
}

- (void)closeAndStop {
    if (self.stopped) {
        return;
    }
    self.stopped = YES;
    [self.pollTimer invalidate];
    self.pollTimer = nil;
    if (self.observingWebView && self.webView) {
        self.observingWebView = NO;
        [self.webView removeObserver:self forKeyPath:@"URL" context:kWebViewKVOContext];
        [self.webView removeObserver:self forKeyPath:@"loading" context:kWebViewKVOContext];
    }
    self.webView.navigationDelegate = nil;
    self.webView.UIDelegate = nil;
    self.window.delegate = nil;
    [self.window orderOut:nil];
    [NSApp stop:nil];
    NSEvent *wake = [NSEvent otherEventWithType:NSEventTypeApplicationDefined
                                       location:NSZeroPoint
                                  modifierFlags:0
                                      timestamp:0.0
                                   windowNumber:0
                                        context:nil
                                        subtype:0
                                          data1:0
                                          data2:0];
    if (wake) {
        [NSApp postEvent:wake atStart:YES];
    }
}

#pragma mark - KVO

- (void)observeValueForKeyPath:(NSString *)keyPath
                      ofObject:(id)object
                        change:(NSDictionary<NSKeyValueChangeKey, id> *)change
                       context:(void *)context {
    if (context != kWebViewKVOContext) {
        [super observeValueForKeyPath:keyPath ofObject:object change:change context:context];
        return;
    }
    if ([NSThread isMainThread]) {
        [self updateNavigationState];
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{
            [self updateNavigationState];
        });
    }
}

#pragma mark - WKNavigationDelegate

- (void)webView:(WKWebView *)webView
    decidePolicyForNavigationAction:(WKNavigationAction *)navigationAction
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decisionHandler {
    BOOL isMainFrame = navigationAction.targetFrame == nil
        || navigationAction.targetFrame.isMainFrame;
    if (isAllowedNavigationURL(navigationAction.request.URL, isMainFrame)) {
        decisionHandler(WKNavigationActionPolicyAllow);
    } else {
        decisionHandler(WKNavigationActionPolicyCancel);
    }
}

- (void)webView:(WKWebView *)webView
    didStartProvisionalNavigation:(WKNavigation *)navigation {
    [self updateNavigationState];
}

- (void)webView:(WKWebView *)webView didCommitNavigation:(WKNavigation *)navigation {
    [self updateNavigationState];
}

- (void)webView:(WKWebView *)webView didFinishNavigation:(WKNavigation *)navigation {
    [self updateNavigationState];
    if (isMusicOrigin(webView.URL) && !self.checking) {
        self.statusLabel.stringValue = @"Проверяем сессию YouTube Music…";
        [self tryCompleteSession];
    }
}

- (void)webView:(WKWebView *)webView
    didFailProvisionalNavigation:(WKNavigation *)navigation
                       withError:(NSError *)error {
    [self handleNavigationError:error];
}

- (void)webView:(WKWebView *)webView
    didFailNavigation:(WKNavigation *)navigation
            withError:(NSError *)error {
    [self handleNavigationError:error];
}

- (void)handleNavigationError:(NSError *)error {
    if (self.stopped) {
        return;
    }
    // Ignore normal cancellations caused by redirects, reloading, or blocked non-HTTPS actions.
    if (([error.domain isEqualToString:NSURLErrorDomain] && error.code == NSURLErrorCancelled)
        || ([error.domain isEqualToString:@"WebKitErrorDomain"] && error.code == 102)) {
        return;
    }
    [self showFailure:@"Не удалось загрузить страницу. Проверь сеть и нажми «Обновить»."];
}

#pragma mark - WKUIDelegate

- (WKWebView *)webView:(WKWebView *)webView
    createWebViewWithConfiguration:(WKWebViewConfiguration *)configuration
               forNavigationAction:(WKNavigationAction *)navigationAction
                    windowFeatures:(WKWindowFeatures *)windowFeatures {
    NSURL *url = navigationAction.request.URL;
    if (isAllowedNavigationURL(url, YES)
        && (!navigationAction.targetFrame || !navigationAction.targetFrame.isMainFrame)) {
        [webView loadRequest:navigationAction.request];
    }
    return nil;
}

- (void)dealloc {
    [_pollTimer invalidate];
    _pollTimer = nil;
    if (_observingWebView && _webView) {
        _observingWebView = NO;
        [_webView removeObserver:self forKeyPath:@"URL" context:kWebViewKVOContext];
        [_webView removeObserver:self forKeyPath:@"loading" context:kWebViewKVOContext];
    }
}

@end

int fkmusic_youtube_login_open(
    const char *store_uuid_utf8,
    FkValidateSessionFn validate_fn,
    void *ctx
) {
    @autoreleasepool {
        if (!store_uuid_utf8 || !validate_fn) {
            return 1;
        }
        NSString *uuidString = [NSString stringWithUTF8String:store_uuid_utf8];
        if (!uuidString) {
            return 1;
        }
        NSUUID *uuid = [[NSUUID alloc] initWithUUIDString:uuidString];
        if (!uuid) {
            return 1;
        }

        NSApplication *app = [NSApplication sharedApplication];
        FkYoutubeLoginController *controller =
            [[FkYoutubeLoginController alloc] initWithStoreUUID:uuid
                                                     validateFn:validate_fn
                                                    validateCtx:ctx];
        app.delegate = controller;
        [app run];
        app.delegate = nil;
        return 0;
    }
}

int fkmusic_youtube_login_clear(const char *store_uuid_utf8) {
    @autoreleasepool {
        if (!store_uuid_utf8) {
            return 1;
        }
        NSString *uuidString = [NSString stringWithUTF8String:store_uuid_utf8];
        if (!uuidString) {
            return 1;
        }
        NSUUID *uuid = [[NSUUID alloc] initWithUUIDString:uuidString];
        if (!uuid) {
            return 1;
        }
        if (@available(macOS 14.0, *)) {
            __block BOOL done = NO;
            __block BOOL succeeded = NO;
            [WKWebsiteDataStore fetchAllDataStoreIdentifiers:^(NSArray<NSUUID *> *identifiers) {
                if (![identifiers containsObject:uuid]) {
                    succeeded = YES;
                    done = YES;
                    CFRunLoopStop(CFRunLoopGetMain());
                    return;
                }
                [WKWebsiteDataStore removeDataStoreForIdentifier:uuid
                                               completionHandler:^(NSError * _Nullable error) {
                    succeeded = (error == nil);
                    done = YES;
                    CFRunLoopStop(CFRunLoopGetMain());
                }];
            }];
            NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:5.0];
            while (!done && [deadline timeIntervalSinceNow] > 0.0) {
                [[NSRunLoop mainRunLoop] runMode:NSDefaultRunLoopMode
                                      beforeDate:[NSDate dateWithTimeIntervalSinceNow:0.05]];
            }
            return (done && succeeded) ? 0 : 1;
        }
        return 0;
    }
}
