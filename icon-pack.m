// Writes Assets.car with an icon for light and dark, as Apple's Icon Composer and Xcode would. Uses macOS's own CoreUI.
// icon-pack FOLDER OUT.car LIGHT-TOP LIGHT-BOTTOM DARK-TOP DARK-BOTTOM; FOLDER has light.png, "light ball.png" and "dark ball.png"
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <dlfcn.h>
#import <objc/message.h>
#define SEND(type, ...) ((type(*)(id, SEL, ##__VA_ARGS__))objc_msgSend)
typedef struct { uint16_t name, value; } Token;
static id store;
static void u32(NSMutableData *d, uint32_t v) { [d appendBytes:&v length:4]; }
static void f32(NSMutableData *d, float v) { [d appendBytes:&v length:4]; }
static void text(NSMutableData *d, NSString *s) { const char *c = s.UTF8String; u32(d, (uint32_t)strlen(c) + 1); [d appendBytes:c length:strlen(c) + 1]; }
static void part(NSMutableData *d, uint32_t tag, NSData *v) { u32(d, tag); u32(d, (uint32_t)v.length); [d appendData:v]; }
static NSData *record(int layout, NSString *name, uint32_t w, uint32_t h, NSData *info, NSData *data) {
    NSMutableData *d = [NSMutableData dataWithBytes:"ISTC" length:4]; BOOL layers = layout == 1019 || layout == 1020;
    u32(d, 1); u32(d, 0); u32(d, w); u32(d, h); u32(d, layers ? 100 : 0); u32(d, layers ? 'DATA' : 0); u32(d, 0); u32(d, 0); u32(d, layout);
    char n[128] = {0}; strlcpy(n, name.UTF8String, 128); [d appendBytes:n length:128];
    u32(d, (uint32_t)info.length); u32(d, 1); u32(d, 0); u32(d, (uint32_t)data.length); [d appendData:info]; [d appendData:data];
    return d;
}
static NSMutableData *plain(BOOL opaque) { NSMutableData *i = [NSMutableData new], *a = [NSMutableData new], *b = [NSMutableData new]; u32(a, 0); if (opaque) f32(a, 1); else u32(a, 0); u32(b, 1); part(i, 0x3EC, a); part(i, 0x3EE, b); return i; }
static void put(NSData *d, int kind, int id_, int scale, int size, int look) {
    uint16_t raw[9] = {look, 0, 85, kind, 0, id_, size, 0, scale}; // in the order of the key format below
    if (!SEND(BOOL, id, id)(store, sel_registerName("setAsset:forKey:"), d, [NSData dataWithBytes:raw length:sizeof raw])) { fprintf(stderr, "could not store %d %d\n", kind, id_); exit(1); }
}
static void name(NSString *n, int kind, int id_) { Token k[] = {{1, 85}, {2, kind}, {17, id_}, {0, 0}}; SEND(void, const Token *, CGPoint, const char *)(store, sel_registerName("setRenditionKey:hotSpot:forName:"), k, CGPointZero, n.UTF8String); }
static void picture(NSString *file, int px, int kind, int id_, int scale, int size) {
    CGImageSourceRef s = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:file], NULL); CGImageRef im = s ? CGImageSourceCreateImageAtIndex(s, 0, NULL) : NULL;
    if (!im) { fprintf(stderr, "no picture %s\n", file.UTF8String); exit(1); }
    id g = SEND(id, CGSize, unsigned, short)([NSClassFromString(@"CSIGenerator") alloc], sel_registerName("initWithCanvasSize:sliceCount:layout:"), CGSizeMake(px, px), 1, 12);
    id b = SEND(id, unsigned, unsigned)([NSClassFromString(@"CSIBitmapWrapper") alloc], sel_registerName("initWithPixelWidth:pixelHeight:"), px, px);
    SEND(void, unsigned)(b, sel_registerName("setPixelFormat:"), 'ARGB'); [b setValue:@1 forKey:@"colorSpaceID"];
    CGContextRef c = SEND(CGContextRef)(b, sel_registerName("bitmapContext")); CGContextSetInterpolationQuality(c, kCGInterpolationHigh); CGContextDrawImage(c, CGRectMake(0, 0, px, px), im);
    SEND(void, id)(g, sel_registerName("addBitmap:"), b); SEND(void, CGRect)(g, sel_registerName("addSliceRect:"), CGRectMake(0, 0, px, px));
    SEND(void, id)(g, sel_registerName("setName:"), [NSString stringWithFormat:@"%@ %d.png", file.lastPathComponent.stringByDeletingPathExtension, px]);
    SEND(void, unsigned)(g, sel_registerName("setPixelFormat:"), 'ARGB'); [g setValue:@1 forKey:@"colorSpaceID"]; [g setValue:@(scale) forKey:@"scaleFactor"];
    put(SEND(id, BOOL)(g, sel_registerName("CSIRepresentationWithCompression:"), YES), kind, id_, scale, size, 0);
}
/// What lies on what: a background and a group (stack), or the pictures in a group.
static NSData *layers(NSArray<NSArray<NSNumber *> *> *what, uint32_t side, BOOL stack) {
    NSMutableData *a = [NSMutableData new], *b = [NSMutableData new], *c = [NSMutableData new], *e = [NSMutableData new], *o = [NSMutableData new], *t = [NSMutableData new], *i = [NSMutableData new]; uint32_t n = (uint32_t)what.count;
    for (NSMutableData *d in @[a, b, c, e]) { u32(d, n); u32(d, 0); }
    for (NSArray<NSNumber *> *l in what) {
        u32(a, 0); u32(a, 0); u32(a, 0); u32(a, side); u32(a, side); u32(a, 0); f32(a, 1); u32(a, 16); Token k[] = {{1, 85}, {2, l[0].intValue}, {17, l[1].intValue}, {0, 0}}; [a appendBytes:k length:16];
        u32(b, 0); u32(b, 0); u32(b, 1); [b appendBytes:"" length:1];
        for (int j = 0; j < 5; j++) u32(c, 0);
        for (int j = 0; j < 3; j++) u32(e, 0);
    }
    u32(o, 0); f32(o, 1); u32(t, 1);
    part(i, 0x3F4, a); part(i, 0x3FC, b); part(i, 0x3FD, c); part(i, 0x3FE, e); part(i, 0x3EC, o);
    if (stack) { NSMutableData *u = [NSMutableData new]; const char *s = "public.layeredimage"; u32(u, 20); u32(u, 0); [u appendBytes:s length:20]; part(i, 0x3ED, u); }
    part(i, 0x3EE, t);
    return i;
}
int main(int n, char **v) { @autoreleasepool {
    dlopen("/System/Library/PrivateFrameworks/CoreUI.framework/CoreUI", RTLD_NOW);
    NSString *in = @(v[1]), *out = @(v[2]); [NSFileManager.defaultManager removeItemAtPath:out error:nil];
    store = SEND(id, id)([NSClassFromString(@"CUIMutableCommonAssetStorage") alloc], sel_registerName("initWithPath:"), out);
    NSMutableData *f = [NSMutableData dataWithBytes:"tmfk" length:4]; u32(f, 0); u32(f, 9); for (NSNumber *t in @[@7, @13, @1, @2, @3, @17, @9, @11, @12]) u32(f, t.unsignedIntValue);
    SEND(void, id)(store, sel_registerName("setKeyFormatData:"), f);
    SEND(void, unsigned)(store, sel_registerName("setSchemaVersion:"), 2); SEND(void, unsigned)(store, sel_registerName("setStorageVersion:"), 17);
    SEND(void, id)(store, sel_registerName("setDeploymentPlatformVersion:"), @"26.0"); [store setValue:@1 forKey:@"colorSpaceID"]; [store setValue:@1 forKey:@"keySemantics"];
    SEND(void, id)(store, sel_registerName("setDeploymentPlatform:"), @"macosx");
    NSDictionary *looks = @{@"NSAppearanceNameSystem": @0, @"NSAppearanceNameDarkAqua": @1, @"NSAppearanceNameAqua": @8, @"ISAppearanceTintable": @10};
    for (NSString *k in looks) SEND(void, unsigned short, id)(store, sel_registerName("setAppearanceIdentifier:forName:"), [looks[k] intValue], k);
    enum { ICON = 101, FIRST = 200 };
    // the flat icon, for places that want a plain picture
    NSMutableData *sizes = [NSMutableData new]; [sizes appendBytes:"SISM" length:4]; u32(sizes, 1); u32(sizes, 7);
    int px[] = {16, 32, 64, 128, 256, 512, 1024};
    for (int i = 0; i < 7; i++) { u32(sizes, px[i]); u32(sizes, px[i]); u32(sizes, i + 1); int s = i < 6 ? 2 : 1; picture([in stringByAppendingPathComponent:@"light.png"], px[i] * s, 220, ICON, s, i + 1); }
    put(record(1010, @"AppIcon", 0, 0, plain(NO), sizes), 218, ICON, 1, 0, 0); name(@"AppIcon", 218, ICON);
    for (int d = 0; d < 2; d++) {
        NSString *w = d ? @"dark" : @"light", *names[2]; int base = FIRST + d * 10;
        for (int e = 0; e < 2; e++) {
            unsigned rgb = (unsigned)strtoul(v[3 + d * 2 + e] + 1, NULL, 16); names[e] = [NSString stringWithFormat:@"AppIcon_Assets/%@ %d", w, e];
            NSMutableData *c = [NSMutableData new]; [c appendBytes:"RLOC" length:4]; u32(c, 1); u32(c, 1); u32(c, 4); double q[4] = {(rgb >> 16 & 255) / 255., (rgb >> 8 & 255) / 255., (rgb & 255) / 255., 1}; [c appendBytes:q length:32];
            put(record(1009, names[e], 0, 0, plain(NO), c), 217, base + e, 1, 0, 0); name(names[e], 217, base + e);
        }
        NSMutableData *g = [NSMutableData new]; [g appendBytes:"ARGG" length:4]; u32(g, 2); u32(g, 1); u32(g, 0); f32(g, .5); f32(g, 0); f32(g, .5); f32(g, 1); f32(g, 0); text(g, names[0]); f32(g, 1); text(g, names[1]);
        NSString *back = [NSString stringWithFormat:@"AppIcon_Assets/%@ back", w], *ball = [NSString stringWithFormat:@"AppIcon_Assets/%@ ball", w];
        put(record(1021, back, 0, 0, plain(NO), g), 247, base + 2, 1, 0, 0); name(back, 247, base + 2);
        picture([in stringByAppendingFormat:@"/%@ ball.png", w], 1024, 181, base + 3, 1, 0); name(ball, 181, base + 3);
    }
    NSMutableData *raw = [NSMutableData dataWithBytes:"DWAR" length:4]; u32(raw, 0); u32(raw, 0);
    name(@"AppIcon/Group", 246, FIRST + 30);
    for (NSNumber *look in @[@8, @1, @10]) { int base = look.intValue == 8 ? FIRST : FIRST + 10;
        put(record(1020, @"IconGroup", 0, 0, layers(@[@[@181, @(base + 3)]], 1024, NO), raw), 246, FIRST + 30, 1, 0, look.intValue);
        put(record(1019, @"AppIcon.iconstack", 1024, 1024, layers(@[@[@247, @(base + 2)], @[@246, @(FIRST + 30)]], 0, YES), raw), 245, ICON, 1, 0, look.intValue); }
    if (!SEND(BOOL, BOOL)(store, sel_registerName("writeToDiskAndCompact:"), YES)) { fprintf(stderr, "not written\n"); return 1; }
} }
