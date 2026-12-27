#import <AppKit/AppKit.h>
#import <stdatomic.h>

static atomic_bool inverted;

// Returns nil for an event that nobody should see.
static NSEvent *look(NSEvent *event) {
    static BOOL zooms;
    static NSTimeInterval zoomed;
    const NSEventModifierFlags all = NSEventModifierFlagShift | NSEventModifierFlagControl
        | NSEventModifierFlagOption | NSEventModifierFlagCommand;
    inverted = event.directionInvertedFromDevice;
    if ((event.modifierFlags & all) == NSEventModifierFlagOption) {
        zooms = YES;
        zoomed = event.timestamp;
    } else if (event.phase & (NSEventPhaseMayBegin | NSEventPhaseBegan)) {
        zooms = NO;
    }
    // Scrolling coasts on when the fingers are gone. A zoom would go too far, and pan once Option
    // is gone as well. Rune gets several events at a time and can't always tell them apart.
    const BOOL coasts = event.momentumPhase != NSEventPhaseNone;
    // Fingers also go on for a moment after Option is let go, and that isn't meant to pan either.
    const NSTimeInterval since = event.timestamp - zoomed;
    const BOOL lingers = since > 0 && since < 0.25 && !(event.phase & ~NSEventPhaseChanged);
    return zooms && (coasts || lingers) ? nil : event;
}

void tables_scrolling_watch(void) {
    static id monitor;
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!monitor) {
            monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskScrollWheel
                                                            handler:^(NSEvent *event) {
                return look(event);
            }];
        }
    });
}

bool tables_scrolling_inverted(void) {
    return inverted;
}

bool tables_scrolling_passes(bool option, CGScrollPhase phase, CGMomentumScrollPhase momentum,
    double time) {
    CGEventRef event = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 1, -10);
    CGEventSetFlags(event, option ? kCGEventFlagMaskAlternate : 0);
    CGEventSetTimestamp(event, time * NSEC_PER_SEC);
    CGEventSetIntegerValueField(event, kCGScrollWheelEventScrollPhase, phase);
    CGEventSetIntegerValueField(event, kCGScrollWheelEventMomentumPhase, momentum);
    NSEvent *seen = look([NSEvent eventWithCGEvent:event]);
    CFRelease(event);
    return seen != nil;
}
