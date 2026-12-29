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

static BOOL number(id value) {
    return [value isKindOfClass:NSNumber.class] && isfinite([value doubleValue]);
}

// A color is one number with its red, green and blue, or null for none.
static BOOL maybe(id value) { return !value || value == NSNull.null || number(value); }

static CGFloat part(NSNumber *color, int shift) {
    return (color.unsignedIntegerValue >> shift & 255) / 255.0;
}

// The lines around a cell from the top on, clockwise: each its width, whether it is dashed, and its color.
static BOOL valid_borders(id sides) {
    if (!sides) return YES;
    if (![sides isKindOfClass:NSArray.class] || [sides count] != 4) return NO;
    for (id side in sides) {
        if (side == NSNull.null) continue;
        if (![side isKindOfClass:NSArray.class] || [side count] != 3) return NO;
        for (id value in side) if (!number(value)) return NO;
    }
    return YES;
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
        // The line around a cell: its width and its color.
        id line = op[@"line"];
        if (line && line != NSNull.null && (![line isKindOfClass:NSArray.class] || [line count] != 2 ||
            !number(line[0]) || !number(line[1]))) return NO;
        if (!maybe(op[@"fill"]) || !maybe(op[@"color"]) ||
            !maybe(op[@"valign"]) || !maybe(op[@"italic"]) || !maybe(op[@"underline"]) ||
            !maybe(op[@"cut"]) || !valid_borders(op[@"borders"])) return NO;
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

static void draw_borders(CGContextRef context, CGRect r, NSArray *sides) {
    CGFloat right = CGRectGetMaxX(r), bottom = CGRectGetMaxY(r);
    CGPoint ends[4][2] = {
        {{r.origin.x, r.origin.y}, {right, r.origin.y}},
        {{right, r.origin.y}, {right, bottom}},
        {{r.origin.x, bottom}, {right, bottom}},
        {{r.origin.x, r.origin.y}, {r.origin.x, bottom}},
    };
    for (NSUInteger i = 0; i < 4; i++) {
        NSArray *side = sides[i];
        if ((id)side == NSNull.null) continue;
        CGFloat width = [side[0] doubleValue], dashes[2] = {width * 6, width * 4};
        CGContextSaveGState(context);
        CGContextSetRGBStrokeColor(context, part(side[2], 16), part(side[2], 8), part(side[2], 0), 1);
        CGContextSetLineWidth(context, width);
        if ([side[1] boolValue]) CGContextSetLineDash(context, 0, dashes, 2);
        CGContextStrokeLineSegments(context, ends[i], 2);
        CGContextRestoreGState(context);
    }
}

static BOOL draw_table(CGContextRef context, NSArray *ops, TablesPictures *pictures) {
    for (NSDictionary *op in ops) {
        CGRect r;
        rect(op[@"r"], &r);
        NSNumber *fill = op[@"fill"];
        if (!number(fill)) continue;
        CGContextSetRGBFillColor(context, part(fill, 16), part(fill, 8), part(fill, 0), 1);
        // A little under the next cell, or a gap would shine through between them.
        if (op[@"table"]) r = CGRectMake(r.origin.x, r.origin.y, r.size.width + .3, r.size.height + .3);
        CGContextFillRect(context, r);
    }
    // Lines come after all fills, which would cover half of them.
    for (NSDictionary *op in ops) {
        CGRect r;
        rect(op[@"r"], &r);
        NSArray *line = op[@"line"];
        if (!line || (id)line == NSNull.null) continue;
        CGContextSetRGBStrokeColor(context, part(line[1], 16), part(line[1], 8), part(line[1], 0), 1);
        CGContextSetLineWidth(context, [line[0] doubleValue]);
        CGContextStrokeRect(context, r);
    }
    for (NSDictionary *op in ops) {
        CGRect r;
        rect(op[@"r"], &r);
        if (op[@"borders"]) draw_borders(context, r, op[@"borders"]);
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
        BOOL cut = number(op[@"cut"]) && [op[@"cut"] boolValue];
        if (cut) paragraph.lineBreakMode = NSLineBreakByTruncatingTail;
        CGFloat size = [op[@"size"] doubleValue];
        NSFont *font = [NSFont systemFontOfSize:size
            weight:[op[@"bold"] boolValue] ? NSFontWeightBold : NSFontWeightRegular];
        if (number(op[@"italic"]) && [op[@"italic"] boolValue]) {
            NSFontDescriptor *upright = font.fontDescriptor;
            NSFontDescriptorSymbolicTraits traits = upright.symbolicTraits | NSFontDescriptorTraitItalic;
            font = [NSFont fontWithDescriptor:[upright fontDescriptorWithSymbolicTraits:traits] size:size] ?: font;
        }
        NSNumber *color = number(op[@"color"]) ? op[@"color"] : @0;
        NSMutableDictionary *attributes = [@{
            NSFontAttributeName: font,
            NSForegroundColorAttributeName: [NSColor colorWithDeviceRed:part(color, 16)
                green:part(color, 8) blue:part(color, 0) alpha:1],
            NSParagraphStyleAttributeName: paragraph,
        } mutableCopy];
        if ([op[@"strike"] boolValue]) attributes[NSStrikethroughStyleAttributeName] = @(NSUnderlineStyleSingle);
        if (number(op[@"underline"]) && [op[@"underline"] boolValue]) {
            attributes[NSUnderlineStyleAttributeName] = @(NSUnderlineStyleSingle);
        }
        if (number(op[@"valign"])) {
            // The part of the room that is left over goes above the text.
            CGFloat needed = ceil([op[@"text"] boundingRectWithSize:NSMakeSize(text.size.width, CGFLOAT_MAX)
                options:NSStringDrawingUsesLineFragmentOrigin attributes:attributes].size.height);
            CGFloat free = text.size.height - needed;
            if (free > 0 || cut) {
                text.origin.y += free * [op[@"valign"] doubleValue];
                text.size.height = needed;
            }
        }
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
