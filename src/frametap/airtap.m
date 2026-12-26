// the same as frametap.c, for a game that hands its frames to its window through the system's own OpenGL
// context: each finished frame is copied on the graphics card into a surface another process can open, and
// $PEPTIDE_FRAMETAP says which surface, its size, and how many frames have gone by. built by build.sh into
// airtap.dylib, which is kept beside this file.
#define GL_SILENCE_DEPRECATION 1
#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>
#include <OpenGL/OpenGL.h>
#include <OpenGL/gl.h>
#include <OpenGL/glext.h>
#include <OpenGL/CGLIOSurface.h>
#include <IOSurface/IOSurface.h>
#include <notify.h>
#include <time.h>
#include <sys/mman.h>
#include <fcntl.h>
// (want_*: the size Peptide shows the game at, in points, and that screen's scale in hundredths; 0 while it has not said)
struct tap_info { unsigned int magic, surface, width, height; unsigned long long frames, copy_ns, last_ns; unsigned int want_w, want_h, want_scale, pad; };
// (the clock Peptide reads too: nanoseconds, the same under Rosetta)
static unsigned long long now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
static void hide_windows(void);
static struct tap_info *info; static IOSurfaceRef surf; static GLuint tex, fbo; static int sw, sh;
static void num(CFMutableDictionaryRef d, CFStringRef k, int v) { CFNumberRef n = CFNumberCreate(NULL, kCFNumberIntType, &v); CFDictionarySetValue(d, k, n); CFRelease(n); }
static int ensure(int w, int h) {
    if (!info) { const char *path = getenv("PEPTIDE_FRAMETAP"); if (!path) return 0; int fd = open(path, O_RDWR | O_CREAT, 0600); if (fd < 0) return 0; if (ftruncate(fd, sizeof *info)) { close(fd); return 0; }
        info = mmap(NULL, sizeof *info, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0); close(fd); if (info == MAP_FAILED) { info = NULL; return 0; } memset(info, 0, sizeof *info); info->magic = 0x50455054; }
    if (surf && w == sw && h == sh) return 1;
    if (surf) { glDeleteFramebuffersEXT(1, &fbo); glDeleteTextures(1, &tex); CFRelease(surf); surf = NULL; }
    CFMutableDictionaryRef d = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    num(d, kIOSurfaceWidth, w); num(d, kIOSurfaceHeight, h); num(d, kIOSurfaceBytesPerElement, 4); num(d, kIOSurfacePixelFormat, 'BGRA'); CFDictionarySetValue(d, kIOSurfaceIsGlobal, kCFBooleanTrue);
    surf = IOSurfaceCreate(d); CFRelease(d); if (!surf) return 0;
    glGenTextures(1, &tex); glBindTexture(GL_TEXTURE_RECTANGLE_ARB, tex);
    CGLError e = CGLTexImageIOSurface2D(CGLGetCurrentContext(), GL_TEXTURE_RECTANGLE_ARB, GL_RGBA, w, h, GL_BGRA, GL_UNSIGNED_INT_8_8_8_8_REV, surf, 0);
    glGenFramebuffersEXT(1, &fbo); glBindFramebufferEXT(GL_DRAW_FRAMEBUFFER_EXT, fbo);
    glFramebufferTexture2DEXT(GL_DRAW_FRAMEBUFFER_EXT, GL_COLOR_ATTACHMENT0_EXT, GL_TEXTURE_RECTANGLE_ARB, tex, 0);
    GLenum ok = glCheckFramebufferStatusEXT(GL_DRAW_FRAMEBUFFER_EXT);
    if (e || ok != GL_FRAMEBUFFER_COMPLETE_EXT) { CFRelease(surf); surf = NULL; return 0; }
    sw = w; sh = h; info->surface = IOSurfaceGetID(surf); info->width = w; info->height = h; return 1;
}
static void tap(NSOpenGLContext *ctx) {
    NSView *v = ctx.view; if (!v || !CGLGetCurrentContext()) return; NSRect b = [v convertRectToBacking:v.bounds]; int w = (int)b.size.width, h = (int)b.size.height; if (w <= 0 || h <= 0) return;
    unsigned long long t0 = now_ns(); GLint rd, dr, tx; glGetIntegerv(GL_READ_FRAMEBUFFER_BINDING_EXT, &rd); glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING_EXT, &dr); glGetIntegerv(GL_TEXTURE_BINDING_RECTANGLE_ARB, &tx);
    if (ensure(w, h)) { glBindFramebufferEXT(GL_READ_FRAMEBUFFER_EXT, 0); glBindFramebufferEXT(GL_DRAW_FRAMEBUFFER_EXT, fbo);
        glBlitFramebufferEXT(0, 0, w, h, 0, h, w, 0, GL_COLOR_BUFFER_BIT, GL_NEAREST); glFlush();
        info->frames++; info->copy_ns += now_ns() - t0; info->last_ns = now_ns();
        notify_post("peptide.frametap"); if (info->frames % 30 == 1) hide_windows(); }   // (Peptide wakes on this rather than looking at the file over and over; now and then a window the game made later is hidden too)
    glBindFramebufferEXT(GL_READ_FRAMEBUFFER_EXT, rd); glBindFramebufferEXT(GL_DRAW_FRAMEBUFFER_EXT, dr); glBindTexture(GL_TEXTURE_RECTANGLE_ARB, tx);
}
// with $PEPTIDE_FRAMETAP_HIDE set the game is seen only in Peptide: its windows are made see-through and let the
// pointer through, and it keeps out of the Dock and the app switcher (it still runs and draws, and is driven from Peptide)
static void hide_windows(void) {
    static BOOL policy; if (!getenv("PEPTIDE_FRAMETAP_HIDE")) return;
    if (!policy) { policy = YES; [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory]; }
    for (NSWindow *w in NSApp.windows) { if (w.alphaValue == 0) continue; w.alphaValue = 0; w.ignoresMouseEvents = YES; w.hasShadow = NO; }
}
static IMP was;
// its window is made the size it is shown at, so its picture fits there with nothing cut off (asked once for each size wanted).
// in points whatever the screen's scale: it draws on the processor, and four times the pixels is four times the work
static void fit(NSView *v) {
    static unsigned int asked_w, asked_h; if (!info || !v.window || !info->want_w || !info->want_h || (info->want_w == asked_w && info->want_h == asked_h)) return;
    asked_w = info->want_w; asked_h = info->want_h; NSWindow *w = v.window; NSSize size = NSMakeSize(asked_w, asked_h);
    dispatch_async(dispatch_get_main_queue(), ^{ [w setContentSize:size]; });
}
static void flushed(id self, SEL _cmd) { tap(self); ((void (*)(id, SEL))was)(self, _cmd); fit(((NSOpenGLContext *)self).view); }
__attribute__((constructor)) static void start(void) {
    Method m = class_getInstanceMethod([NSOpenGLContext class], @selector(flushBuffer));
    if (m) was = method_setImplementation(m, (IMP)flushed);
}
