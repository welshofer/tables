#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ImageIO/ImageIO.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

static CGImageSourceRef source(NSData *data) CF_RETURNS_RETAINED {
    return CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
}

// The picture as a camera held upright saw it, at most this many pixels on its longer side.
static CGImageRef upright(CGImageSourceRef source, size_t most) CF_RETURNS_RETAINED {
    NSDictionary *options = @{
        (__bridge id)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
        (__bridge id)kCGImageSourceCreateThumbnailWithTransform: @YES,
        (__bridge id)kCGImageSourceShouldCacheImmediately: @YES,
        (__bridge id)kCGImageSourceThumbnailMaxPixelSize: @(most),
    };
    return CGImageSourceCreateThumbnailAtIndex(source, CGImageSourceGetPrimaryImageIndex(source),
                                               (__bridge CFDictionaryRef)options);
}

static NSDictionary *properties(CGImageSourceRef source) {
    return CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(
        source, CGImageSourceGetPrimaryImageIndex(source), NULL));
}

static NSData *encode(CGImageRef image, CFStringRef type, NSDictionary *options) {
    NSMutableData *data = [NSMutableData data];
    CGImageDestinationRef out =
        CGImageDestinationCreateWithData((__bridge CFMutableDataRef)data, type, 1, NULL);
    if (!out) return nil;
    CGImageDestinationAddImage(out, image, (__bridge CFDictionaryRef)options);
    BOOL done = CGImageDestinationFinalize(out);
    CFRelease(out);
    return done ? data : nil;
}

// Any picture in eight bits of red, green and blue, whatever its colors were made of.
static CGImageRef plain(CGImageRef image) CF_RETURNS_RETAINED {
    size_t w = CGImageGetWidth(image), h = CGImageGetHeight(image);
    CGColorSpaceRef from = CGImageGetColorSpace(image);
    BOOL wide = from && CGColorSpaceIsWideGamutRGB(from);
    CGColorSpaceRef color = CGColorSpaceCreateWithName(wide ? kCGColorSpaceDisplayP3 : kCGColorSpaceSRGB);
    CGContextRef context =
        CGBitmapContextCreate(NULL, w, h, 8, 0, color, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(color);
    if (!context) return NULL;
    CGContextDrawImage(context, CGRectMake(0, 0, w, h), image);
    CGImageRef made = CGBitmapContextCreateImage(context);
    CGContextRelease(context);
    return made;
}

bool tables_image_size(const unsigned char *bytes, size_t length, double *size) {
    @autoreleasepool {
        CGImageSourceRef from = source([NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO]);
        if (!from) return false;
        NSDictionary *found = properties(from);
        CFRelease(from);
        double w = [found[(__bridge id)kCGImagePropertyPixelWidth] doubleValue];
        double h = [found[(__bridge id)kCGImagePropertyPixelHeight] doubleValue];
        bool turned = [found[(__bridge id)kCGImagePropertyOrientation] intValue] >= 5;
        size[0] = turned ? h : w;
        size[1] = turned ? w : h;
        return w >= 1 && h >= 1;
    }
}

unsigned char *tables_image_png(const unsigned char *bytes, size_t length, size_t most, size_t *made) {
    @autoreleasepool {
        *made = 0;
        CGImageSourceRef from = source([NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO]);
        if (!from) return NULL;
        CGImageRef image = upright(from, most);
        CFRelease(from);
        if (!image) return NULL;
        CGImageRef simple = plain(image);
        CGImageRelease(image);
        if (!simple) return NULL;
        NSData *png = encode(simple, CFSTR("public.png"), @{});
        CGImageRelease(simple);
        unsigned char *copy = png ? malloc(png.length) : NULL;
        if (!copy) return NULL;
        memcpy(copy, png.bytes, png.length);
        *made = png.length;
        return copy;
    }
}

static CGImageRef from_jpeg(NSData *data) CF_RETURNS_RETAINED {
    CGDataProviderRef provider = data ? CGDataProviderCreateWithCFData((__bridge CFDataRef)data) : NULL;
    if (!provider) return NULL;
    CGImageRef image = CGImageCreateWithJPEGDataProvider(provider, NULL, true, kCGRenderingIntentDefault);
    CGDataProviderRelease(provider);
    return image;
}

static BOOL opaque(CGImageRef image) {
    CGImageAlphaInfo alpha = CGImageGetAlphaInfo(image);
    return alpha == kCGImageAlphaNone || alpha == kCGImageAlphaNoneSkipLast || alpha == kCGImageAlphaNoneSkipFirst;
}

// Photos stay JPEG in a PDF, which keeps it small. Everything else is kept without a loss.
CGImageRef tables_image_for_pdf(NSData *data, size_t most) CF_RETURNS_RETAINED {
    CGImageSourceRef from = source(data);
    if (!from) return NULL;
    NSString *type = (__bridge NSString *)CGImageSourceGetType(from);
    BOOL jpeg = [type isEqualToString:@"public.jpeg"];
    BOOL photo = jpeg || [type isEqualToString:@"public.heic"];
    NSDictionary *found = properties(from);
    double longer = MAX([found[(__bridge id)kCGImagePropertyPixelWidth] doubleValue],
                        [found[(__bridge id)kCGImagePropertyPixelHeight] doubleValue]);
    BOOL turned = [found[(__bridge id)kCGImagePropertyOrientation] intValue] > 1;
    BOOL ready = jpeg && !turned && longer <= most &&
        ![found[(__bridge id)kCGImagePropertyColorModel] isEqual:(__bridge id)kCGImagePropertyColorModelCMYK];
    CGImageRef image = ready ? from_jpeg(data) : NULL;
    if (!image) image = upright(from, most);
    CFRelease(from);
    if (!image || !photo || ready || !opaque(image)) return image;
    CGImageRef kept = from_jpeg(encode(image, CFSTR("public.jpeg"),
        @{(__bridge id)kCGImageDestinationLossyCompressionQuality: @0.9}));
    if (!kept) return image;
    CGImageRelease(image);
    return kept;
}
