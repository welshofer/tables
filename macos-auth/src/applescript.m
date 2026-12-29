#import <AppKit/AppKit.h>

// An Apple event as JSON, and JSON as the answer to one. What JSON has no word for is an object
// with a single key, its four-letter type: {"type":"NmTb"}, {"ldt ":3881313295} in seconds since
// 1904, {"file":"/tmp/a.csv"}, and {"obj ":{"want":…,"form":…,"seld":…,"from":…}} for a record.

typedef void (*TablesTake)(void *state, const char *event, void *question);

// Rust reads JSON up to 128 levels deep, and a record takes two of them.
static const NSUInteger deepest = 50;

static NSString *word(FourCharCode code) {
    const UInt32 letters = CFSwapInt32HostToBig(code);
    return [[NSString alloc] initWithBytes:&letters length:4 encoding:NSMacOSRomanStringEncoding];
}

static FourCharCode code(NSString *word) {
    NSData *letters = [word dataUsingEncoding:NSMacOSRomanStringEncoding];
    UInt32 code = 0;
    if (letters.length == sizeof(code)) [letters getBytes:&code length:sizeof(code)];
    return CFSwapInt32BigToHost(code);
}

static id plain(NSAppleEventDescriptor *d, NSUInteger depth) {
    const DescType type = d.descriptorType;
    if (type == typeNull || depth > deepest) return NSNull.null;
    // They stand for what a comparison looks at, and for what a range is in.
    if (type == typeObjectBeingExamined || type == typeCurrentContainer) {
        return @{word(type): NSNull.null};
    }
    if (d.isRecordDescriptor) {
        NSMutableDictionary *fields = [NSMutableDictionary dictionary];
        for (NSInteger i = 1; i <= d.numberOfItems; i++) {
            fields[word([d keywordForDescriptorAtIndex:i])] =
                plain([d descriptorAtIndex:i], depth + 1);
        }
        return @{word(type): fields};
    }
    switch (type) {
        case typeAEList: {
            NSMutableArray *items = [NSMutableArray array];
            for (NSInteger i = 1; i <= d.numberOfItems; i++) {
                [items addObject:plain([d descriptorAtIndex:i], depth + 1)];
            }
            return items;
        }
        case typeBoolean: case typeTrue: case typeFalse:
            return d.booleanValue ? @YES : @NO;
        case typeSInt16: case typeSInt32: case typeSInt64:
        case typeUInt16: case typeUInt32: case typeUInt64:
        case typeIEEE32BitFloatingPoint: case typeIEEE64BitFloatingPoint:
        case type128BitFloatingPoint: case typeDecimalStruct: {
            const double n = d.doubleValue;
            if (!isfinite(n)) return NSNull.null;
            return fabs(n) <= 0x1p53 && n == trunc(n) ? @((long long)n) : @(n);
        }
        case typeType: case typeProperty:
            return @{@"type": word(d.typeCodeValue)};
        case typeEnumerated:
            return @{@"enum": word(d.enumCodeValue)};
        case typeAbsoluteOrdinal: {
            FourCharCode which = 0;
            [d.data getBytes:&which length:sizeof(which)];
            return @{@"abso": word(which)};
        }
        case typeLongDateTime: {
            // As the clock on the wall shows it, so no time zone gets between.
            SInt64 seconds = 0;
            [d.data getBytes:&seconds length:sizeof(seconds)];
            return @{word(type): @(seconds)};
        }
        case typeFileURL: case typeAlias: case typeFSRef: case typeBookmarkData: {
            NSURL *url = d.fileURLValue;
            NSString *path = (url.filePathURL ?: url).path;
            return path ? @{@"file": path} : NSNull.null;
        }
    }
    NSString *text = d.stringValue;
    return text ?: @{word(type): NSNull.null};
}

static NSAppleEventDescriptor *descriptor(id value) {
    if ([value isKindOfClass:NSString.class]) {
        return [NSAppleEventDescriptor descriptorWithString:value];
    }
    if ([value isKindOfClass:NSNumber.class]) {
        if (CFGetTypeID((__bridge CFTypeRef)value) == CFBooleanGetTypeID()) {
            return [NSAppleEventDescriptor descriptorWithBoolean:[value boolValue]];
        }
        const double n = [value doubleValue];
        return fabs(n) <= INT32_MAX && n == trunc(n)
            ? [NSAppleEventDescriptor descriptorWithInt32:(SInt32)n]
            : [NSAppleEventDescriptor descriptorWithDouble:n];
    }
    if ([value isKindOfClass:NSArray.class]) {
        NSAppleEventDescriptor *list = NSAppleEventDescriptor.listDescriptor;
        for (id item in value) [list insertDescriptor:descriptor(item) atIndex:0];
        return list;
    }
    if (![value isKindOfClass:NSDictionary.class]) return NSAppleEventDescriptor.nullDescriptor;
    NSString *kind = [value allKeys].firstObject;
    id inner = value[kind];
    if ([kind isEqual:@"type"]) {
        return [NSAppleEventDescriptor descriptorWithTypeCode:code(inner)];
    }
    if ([kind isEqual:@"enum"]) {
        return [NSAppleEventDescriptor descriptorWithEnumCode:code(inner)];
    }
    if (code(kind) == typeLongDateTime) {
        const SInt64 seconds = [inner longLongValue];
        return [NSAppleEventDescriptor descriptorWithDescriptorType:typeLongDateTime
                                                              bytes:&seconds
                                                             length:sizeof(seconds)];
    }
    NSAppleEventDescriptor *record = NSAppleEventDescriptor.recordDescriptor;
    for (NSString *key in inner) {
        [record setDescriptor:descriptor(inner[key]) forKeyword:code(key)];
    }
    const DescType type = code(kind);
    return type == typeAERecord ? record : [record coerceToDescriptorType:type] ?: record;
}

@interface TablesEvents : NSObject
@property (nonatomic) TablesTake take;
@property (nonatomic) void *state;
@property (nonatomic, copy) NSString *codes;
@end

@implementation TablesEvents
- (void)handle:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    NSMutableDictionary *given = [NSMutableDictionary dictionary];
    for (NSInteger i = 1; i <= event.numberOfItems; i++) {
        given[word([event keywordForDescriptorAtIndex:i])] = plain([event descriptorAtIndex:i], 0);
    }
    // What a tell block is about, and what a comparison should ignore.
    for (NSString *key in @[@"subj", @"cons"]) {
        NSAppleEventDescriptor *about = [event attributeDescriptorForKeyword:code(key)];
        if (about) given[key] = plain(about, 0);
    }
    NSString *name = [word(event.eventClass) stringByAppendingString:word(event.eventID)];
    NSData *json = [NSJSONSerialization dataWithJSONObject:@{@"event": name, @"given": given}
                                                   options:0
                                                     error:nil];
    NSString *text = json ? [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding] : @"";
    // The canvases can be reached on the next turn of the loop. Whoever asks waits until then.
    void *question = (void *)[NSAppleEventManager.sharedAppleEventManager suspendCurrentAppleEvent];
    if (question) self.take(self.state, text.UTF8String, question);
}

- (void)install {
    for (NSUInteger i = 0; i + 8 <= self.codes.length; i += 8) {
        [NSAppleEventManager.sharedAppleEventManager
            setEventHandler:self
                andSelector:@selector(handle:reply:)
              forEventClass:code([self.codes substringWithRange:NSMakeRange(i, 4)])
                 andEventID:code([self.codes substringWithRange:NSMakeRange(i + 4, 4)])];
    }
}
@end

void tables_events_listen(const char *codes, TablesTake take, void *state) {
    @autoreleasepool {
        static TablesEvents *events;
        events = [TablesEvents new];
        events.codes = [NSString stringWithUTF8String:codes];
        events.take = take;
        events.state = state;
        // Now, since an event can be what opens the app.
        [events install];
        // Cocoa reads the dictionary as soon as an event comes that nobody takes, and then takes
        // all of its commands over. So it does that right away, and gives them back.
        [NSNotificationCenter.defaultCenter
            addObserverForName:NSApplicationDidFinishLaunchingNotification
                        object:nil
                         queue:nil
                    usingBlock:^(NSNotification *note) {
                        (void)note;
                        dispatch_async(dispatch_get_main_queue(), ^{
                            (void)NSScriptSuiteRegistry.sharedScriptSuiteRegistry;
                            [events install];
                        });
                    }];
    }
}

void tables_events_answer(void *question, const char *json) {
    @autoreleasepool {
        NSData *text = [NSData dataWithBytes:json length:strlen(json)];
        NSDictionary *answer = [NSJSONSerialization JSONObjectWithData:text options:0 error:nil];
        NSMutableDictionary<NSString *, NSAppleEventDescriptor *> *fields =
            [NSMutableDictionary dictionary];
        for (NSString *key in answer) fields[key] = descriptor(answer[key]);
        dispatch_async(dispatch_get_main_queue(), ^{
            NSAppleEventManager *manager = NSAppleEventManager.sharedAppleEventManager;
            NSAppleEventDescriptor *reply = [manager replyAppleEventForSuspensionID:question];
            for (NSString *key in fields) {
                [reply setParamDescriptor:fields[key] forKeyword:code(key)];
            }
            [manager resumeWithSuspensionID:question];
        });
    }
}
