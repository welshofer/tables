#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

CGImageRef tables_image_for_pdf(NSData *data, size_t most) CF_RETURNS_RETAINED;

// Pictures that ops name by number. Each is made when a page first draws it and let go after the
// last page in a row that does, so that a long canvas never holds all of them.
@interface TablesPictures : NSObject
@property NSMutableArray<NSData *> *data;
@property NSMutableArray<NSNumber *> *most;
@property NSMutableDictionary<NSNumber *, id> *made;
@property NSMutableSet<NSNumber *> *used;
@end

@implementation TablesPictures
- (CGImageRef)picture:(NSNumber *)number {
    [self.used addObject:number];
    if (!self.made[number]) {
        NSUInteger i = number.unsignedIntegerValue;
        self.made[number] = CFBridgingRelease(
            tables_image_for_pdf(self.data[i], self.most[i].unsignedIntegerValue)) ?: NSNull.null;
    }
    id made = self.made[number];
    return made == NSNull.null ? NULL : (__bridge CGImageRef)made;
}

- (void)turn {
    for (NSNumber *number in self.made.allKeys) {
        if (![self.used containsObject:number]) [self.made removeObjectForKey:number];
    }
    [self.used removeAllObjects];
}
@end

static BOOL rect(id value, CGRect *out) {
    if (![value isKindOfClass:NSArray.class] || [value count] != 4) return NO;
    for (id n in value) {
        if (![n isKindOfClass:NSNumber.class] || !isfinite([n doubleValue])) return NO;
    }
    *out = CGRectMake([value[0] doubleValue], [value[1] doubleValue],
                      [value[2] doubleValue], [value[3] doubleValue]);
    return out->size.width >= 0 && out->size.height >= 0;
}

static BOOL valid_ops(id ops, NSUInteger pictures) {
    if (![ops isKindOfClass:NSArray.class]) return NO;
    for (id op in ops) {
        CGRect r;
        if (![op isKindOfClass:NSDictionary.class] || !rect(op[@"r"], &r) ||
            ![op[@"text"] isKindOfClass:NSString.class] ||
            ![op[@"size"] isKindOfClass:NSNumber.class] ||
            !isfinite([op[@"size"] doubleValue]) || [op[@"size"] doubleValue] <= 0 ||
            ![op[@"pad"] isKindOfClass:NSNumber.class] ||
            ![op[@"bold"] isKindOfClass:NSNumber.class] ||
            ![op[@"right"] isKindOfClass:NSNumber.class]) return NO;
        id shade = op[@"shade"];
        if (shade != NSNull.null && ![shade isKindOfClass:NSNumber.class]) return NO;
        if (op[@"text_r"] && !rect(op[@"text_r"], &r)) return NO;
        if (op[@"table"] && ![op[@"table"] isKindOfClass:NSNumber.class]) return NO;
        if (op[@"strike"] && ![op[@"strike"] isKindOfClass:NSNumber.class]) return NO;
        if (op[@"image"]) {
            NSNumber *image = op[@"image"], *opacity = op[@"opacity"];
            if (![image isKindOfClass:NSNumber.class] || image.integerValue < 0 ||
                image.unsignedIntegerValue >= pictures || ![opacity isKindOfClass:NSNumber.class] ||
                !(opacity.doubleValue >= 0 && opacity.doubleValue <= 1)) return NO;
        }
        if (op[@"center"] && ![op[@"center"] isKindOfClass:NSNumber.class]) return NO;
        if (op[@"rgba"]) {
            if (![op[@"rgba"] isKindOfClass:NSString.class] ||
                ![op[@"width"] isKindOfClass:NSNumber.class] ||
                ![op[@"height"] isKindOfClass:NSNumber.class]) return NO;
            NSUInteger w = [op[@"width"] unsignedIntegerValue], h = [op[@"height"] unsignedIntegerValue];
            NSData *data = [[NSData alloc] initWithBase64EncodedString:op[@"rgba"] options:0];
            if (w == 0 || h == 0 || w > 4096 || h > 4096 || data.length != w*h*4) return NO;
        }
    }
    return YES;
}

static void place(CGContextRef context, CGRect r, CGImageRef image, CGFloat opacity) {
    CGContextSaveGState(context);
    CGContextSetAlpha(context, opacity);
    CGContextSetInterpolationQuality(context, kCGInterpolationHigh);
    CGContextTranslateCTM(context, r.origin.x, r.origin.y + r.size.height);
    CGContextScaleCTM(context, 1, -1);
    CGContextDrawImage(context, CGRectMake(0, 0, r.size.width, r.size.height), image);
    CGContextRestoreGState(context);
}

static BOOL draw_table(CGContextRef context, NSArray *ops, TablesPictures *pictures) {
    for (NSDictionary *op in ops) {
        CGRect r;
        rect(op[@"r"], &r);
        if (op[@"shade"] != NSNull.null) {
            CGFloat shade = [op[@"shade"] doubleValue];
            CGContextSetRGBFillColor(context, shade, shade, shade, 1);
            CGContextFillRect(context, r);
            CGContextSetRGBStrokeColor(context, .75, .75, .75, 1);
            CGContextSetLineWidth(context, .4);
            CGContextStrokeRect(context, r);
        }
    }
    for (NSDictionary *op in ops) {
        CGRect r;
        rect(op[@"text_r"] ?: op[@"r"], &r);
        if (op[@"rgba"]) {
            NSData *data = [[NSData alloc] initWithBase64EncodedString:op[@"rgba"] options:0];
            size_t w = [op[@"width"] unsignedIntegerValue], h = [op[@"height"] unsignedIntegerValue];
            CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)data);
            CGColorSpaceRef color = CGColorSpaceCreateDeviceRGB();
            CGImageRef image = CGImageCreate(w,h,8,32,w*4,color,(CGBitmapInfo)kCGImageAlphaLast,provider,NULL,false,kCGRenderingIntentDefault);
            if (image) {
                place(context, r, image, 1);
                CGImageRelease(image);
            }
            CGColorSpaceRelease(color);
            CGDataProviderRelease(provider);
            if (!image) return NO;
            continue;
        }
        if (op[@"image"]) {
            CGImageRef image = [pictures picture:op[@"image"]];
            if (image) {
                place(context, r, image, [op[@"opacity"] doubleValue]);
                continue;
            }
            // Its text says that it is missing.
            CGContextSetRGBFillColor(context, .94, .94, .94, 1);
            CGContextFillRect(context, r);
        }
        CGFloat pad = [op[@"pad"] doubleValue];
        NSRect text = NSMakeRect(r.origin.x + pad, r.origin.y + pad,
            MAX(0, r.size.width - pad * 2), MAX(0, r.size.height - pad * 2));
        NSMutableParagraphStyle *paragraph = [[NSMutableParagraphStyle alloc] init];
        paragraph.alignment = [op[@"right"] boolValue] ? NSTextAlignmentRight :
            [op[@"center"] boolValue] ? NSTextAlignmentCenter : NSTextAlignmentLeft;
        NSMutableDictionary *attributes = [@{
            NSFontAttributeName: [NSFont systemFontOfSize:[op[@"size"] doubleValue]
                weight:[op[@"bold"] boolValue] ? NSFontWeightBold : NSFontWeightRegular],
            NSForegroundColorAttributeName: NSColor.blackColor,
            NSParagraphStyleAttributeName: paragraph,
        } mutableCopy];
        if ([op[@"strike"] boolValue]) attributes[NSStrikethroughStyleAttributeName] = @(NSUnderlineStyleSingle);
        [op[@"text"] drawInRect:text withAttributes:attributes];
    }
    return YES;
}

static BOOL draw(CGContextRef context, NSArray *ops, TablesPictures *pictures) {
    NSUInteger start = 0;
    while (start < ops.count) {
        NSUInteger end = start + 1;
        id table = ops[start][@"table"];
        while (table && end < ops.count && [table isEqual:ops[end][@"table"]]) end++;
        if (!draw_table(context, [ops subarrayWithRange:NSMakeRange(start, end-start)], pictures)) return NO;
        start = end;
    }
    return YES;
}

unsigned char *tables_pdf_make(const char *json, const unsigned char *const *images,
                               const size_t *lengths, const size_t *most, size_t count, size_t *length) {
    @autoreleasepool {
        *length = 0;
        TablesPictures *pictures = [TablesPictures new];
        pictures.data = [NSMutableArray array];
        pictures.most = [NSMutableArray array];
        pictures.made = [NSMutableDictionary dictionary];
        pictures.used = [NSMutableSet set];
        for (size_t i = 0; i < count; i++) {
            [pictures.data addObject:[NSData dataWithBytesNoCopy:(void *)images[i] length:lengths[i] freeWhenDone:NO]];
            [pictures.most addObject:@(most[i])];
        }
        NSData *input = [[NSString stringWithUTF8String:json] dataUsingEncoding:NSUTF8StringEncoding];
        id spec = [NSJSONSerialization JSONObjectWithData:input options:0 error:nil];
        if (![spec isKindOfClass:NSDictionary.class]) return NULL;
        CGRect media;
        if (!rect(spec[@"media"], &media) || media.size.width < 72 || media.size.height < 72) return NULL;
        id pages = spec[@"pages"];
        if (![pages isKindOfClass:NSArray.class] || [pages count] == 0 || [pages count] > 500) return NULL;
        for (id page in pages) {
            CGRect clip;
            if (![page isKindOfClass:NSDictionary.class] || !rect(page[@"clip"], &clip) ||
                !valid_ops(page[@"header"], count) || !valid_ops(page[@"body"], count)) return NULL;
        }
        NSMutableData *data = [NSMutableData data];
        CGDataConsumerRef consumer = CGDataConsumerCreateWithCFData((__bridge CFMutableDataRef)data);
        if (!consumer) return NULL;
        CGContextRef context = CGPDFContextCreate(consumer, &media, NULL);
        CGDataConsumerRelease(consumer);
        if (!context) return NULL;
        NSGraphicsContext *previous = NSGraphicsContext.currentContext;
        for (NSDictionary *page in pages) @autoreleasepool {
            CGPDFContextBeginPage(context, NULL);
            CGContextSaveGState(context);
            CGContextTranslateCTM(context, 0, media.size.height);
            CGContextScaleCTM(context, 1, -1);
            NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithCGContext:context flipped:YES];
            BOOL drawn = draw(context, page[@"header"], pictures);
            CGContextSaveGState(context);
            CGRect clip;
            rect(page[@"clip"], &clip);
            CGContextClipToRect(context, clip);
            drawn = draw(context, page[@"body"], pictures) && drawn;
            CGContextRestoreGState(context);
            CGContextRestoreGState(context);
            CGPDFContextEndPage(context);
            [pictures turn];
            if (!drawn) {
                NSGraphicsContext.currentContext = previous;
                CGPDFContextClose(context);
                CGContextRelease(context);
                return NULL;
            }
        }
        NSGraphicsContext.currentContext = previous;
        CGPDFContextClose(context);
        CGContextRelease(context);
        unsigned char *copy = malloc(data.length);
        if (!copy) return NULL;
        memcpy(copy, data.bytes, data.length);
        *length = data.length;
        return copy;
    }
}
