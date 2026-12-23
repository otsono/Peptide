// a library the game loads as it starts (macOS). each time the game hands a finished frame to its window, the frame is
// copied on the graphics card into a surface another process can open, and a small file ($PEPTIDE_FRAMETAP) says which
// surface that is, its size, and how many frames have gone by. Peptide shows the surface in its own window
// (src/game_view.rs). it sits on the window library's own swap call, so nothing of the game itself is touched.
// built by build.sh into frametap.dylib, which is kept beside this file.
#define GL_SILENCE_DEPRECATION 1
#include <OpenGL/OpenGL.h>
#include <OpenGL/gl3.h>
#include <OpenGL/CGLIOSurface.h>
#include <IOSurface/IOSurface.h>
#include <CoreFoundation/CoreFoundation.h>
#include <objc/runtime.h>
#include <objc/message.h>
#include <notify.h>
#include <time.h>
#include <sys/mman.h>
#include <fcntl.h>
#include <unistd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <objc/runtime.h>
#include <objc/message.h>

typedef struct SDL_Window SDL_Window;
extern void SDL_GL_SwapWindow(SDL_Window *);
extern void SDL_GL_GetDrawableSize(SDL_Window *, int *, int *);

struct tap_info { unsigned int magic, surface, width, height; unsigned long long frames, copy_ns, last_ns; };
// (the clock Peptide reads too: nanoseconds, the same under Rosetta)
static unsigned long long now_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }
static struct tap_info *info;
static IOSurfaceRef surf; static GLuint tex, fbo; static int sw, sh;

static void num(CFMutableDictionaryRef d, CFStringRef k, int v) { CFNumberRef n = CFNumberCreate(NULL, kCFNumberIntType, &v); CFDictionarySetValue(d, k, n); CFRelease(n); }

static int ensure(int w, int h) {
    if (!info) {
        const char *path = getenv("PEPTIDE_FRAMETAP"); if (!path) return 0;
        int fd = open(path, O_RDWR | O_CREAT, 0600); if (fd < 0) return 0;
        if (ftruncate(fd, sizeof *info)) { close(fd); return 0; }
        info = mmap(NULL, sizeof *info, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0); close(fd);
        if (info == MAP_FAILED) { info = NULL; return 0; }
        memset(info, 0, sizeof *info); info->magic = 0x50455054;
    }
    if (surf && w == sw && h == sh) return 1;
    if (surf) { glDeleteFramebuffers(1, &fbo); glDeleteTextures(1, &tex); CFRelease(surf); surf = NULL; }
    CFMutableDictionaryRef d = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    num(d, kIOSurfaceWidth, w); num(d, kIOSurfaceHeight, h); num(d, kIOSurfaceBytesPerElement, 4); num(d, kIOSurfacePixelFormat, 'BGRA');
    CFDictionarySetValue(d, kIOSurfaceIsGlobal, kCFBooleanTrue);
    surf = IOSurfaceCreate(d); CFRelease(d); if (!surf) return 0;
    glGenTextures(1, &tex); glBindTexture(GL_TEXTURE_RECTANGLE, tex);
    CGLError e = CGLTexImageIOSurface2D(CGLGetCurrentContext(), GL_TEXTURE_RECTANGLE, GL_RGBA, w, h, GL_BGRA, GL_UNSIGNED_INT_8_8_8_8_REV, surf, 0);
    glGenFramebuffers(1, &fbo); glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fbo);
    glFramebufferTexture2D(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_RECTANGLE, tex, 0);
    GLenum ok = glCheckFramebufferStatus(GL_DRAW_FRAMEBUFFER);
    fprintf(stderr, "frametap: surface %u %dx%d (cgl %d, fbo %s)\n", IOSurfaceGetID(surf), w, h, (int)e, ok == GL_FRAMEBUFFER_COMPLETE ? "complete" : "INCOMPLETE");
    if (e || ok != GL_FRAMEBUFFER_COMPLETE) { CFRelease(surf); surf = NULL; return 0; }
    sw = w; sh = h; info->surface = IOSurfaceGetID(surf); info->width = w; info->height = h;
    return 1;
}

// with $PEPTIDE_FRAMETAP_HIDE set the game is seen only in Peptide: its windows are made see-through and let the
// pointer through, and it keeps out of the Dock and the app switcher (it still runs and draws, and is driven from Peptide)
typedef id (*msg_id)(id, SEL); typedef void (*msg_dbl)(id, SEL, double); typedef void (*msg_bool)(id, SEL, signed char);
typedef void (*msg_long)(id, SEL, long); typedef id (*msg_at)(id, SEL, unsigned long); typedef unsigned long (*msg_ul)(id, SEL); typedef double (*msg_rd)(id, SEL);
static void hide_windows(void) {
    static int policy; if (!getenv("PEPTIDE_FRAMETAP_HIDE")) return;
    id app = ((msg_id)objc_msgSend)((id)objc_getClass("NSApplication"), sel_registerName("sharedApplication")); if (!app) return;
    if (!policy) { policy = 1; ((msg_long)objc_msgSend)(app, sel_registerName("setActivationPolicy:"), 1); }
    id wins = ((msg_id)objc_msgSend)(app, sel_registerName("windows")); unsigned long n = wins ? ((msg_ul)objc_msgSend)(wins, sel_registerName("count")) : 0;
    for (unsigned long i = 0; i < n; i++) {
        id w = ((msg_at)objc_msgSend)(wins, sel_registerName("objectAtIndex:"), i);
        if (((msg_rd)objc_msgSend)(w, sel_registerName("alphaValue")) == 0.0) continue;
        ((msg_dbl)objc_msgSend)(w, sel_registerName("setAlphaValue:"), 0.0);
        ((msg_bool)objc_msgSend)(w, sel_registerName("setIgnoresMouseEvents:"), 1);
        ((msg_bool)objc_msgSend)(w, sel_registerName("setHasShadow:"), 0);
    }
}

static void tap_swap(SDL_Window *win) {
    int w = 0, h = 0;
    if (CGLGetCurrentContext()) {
        SDL_GL_GetDrawableSize(win, &w, &h);
        if (w > 0 && h > 0) {
            unsigned long long t0 = now_ns();
            GLint rd, dr, tx; glGetIntegerv(GL_READ_FRAMEBUFFER_BINDING, &rd); glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &dr); glGetIntegerv(GL_TEXTURE_BINDING_RECTANGLE, &tx);
            if (ensure(w, h)) {
                glBindFramebuffer(GL_READ_FRAMEBUFFER, 0); glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fbo);
                glBlitFramebuffer(0, 0, w, h, 0, h, w, 0, GL_COLOR_BUFFER_BIT, GL_NEAREST);   // (turned over: a surface's first row is its top)
                glFlush();
                info->frames++; info->copy_ns += now_ns() - t0; info->last_ns = now_ns();
                notify_post("peptide.frametap");   // (Peptide wakes on this rather than looking at the file over and over)
                if (info->frames % 30 == 1) hide_windows();   // (now and then: a window the game makes later is hidden too)
            }
            glBindFramebuffer(GL_READ_FRAMEBUFFER, rd); glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dr); glBindTexture(GL_TEXTURE_RECTANGLE, tx);
        }
    }
    SDL_GL_SwapWindow(win);
}
__attribute__((used)) static struct { const void *replacement, *replacee; } interpose_swap __attribute__((section("__DATA,__interpose"))) = { (const void *)tap_swap, (const void *)SDL_GL_SwapWindow };

// memory the game asks for is given on a 64 KB boundary, which it needs and the system does not promise: with this
// library and several injections loaded, about one start in fifteen got blocks off the boundary and crashed
#define BOUND 0x10000UL
static void *tap_mmap(void *at, size_t size, int prot, int flags, int fd, off_t off) {
    char *got = mmap(at, size, prot, flags, fd, off);
    if (got == MAP_FAILED || !((unsigned long)got & (BOUND - 1)) || (flags & (MAP_ANON | MAP_FIXED)) != MAP_ANON || prot != (PROT_READ | PROT_WRITE) || size < BOUND) return got;
    munmap(got, size);
    size = (size + getpagesize() - 1) & ~(size_t)(getpagesize() - 1);
    got = mmap(at, size + BOUND, prot, flags, fd, off); if (got == MAP_FAILED) return got;
    char *to = (char *)(((unsigned long)got + BOUND - 1) & ~(BOUND - 1));
    if (to > got) munmap(got, to - got);
    if (got + BOUND > to) munmap(to + size, got + BOUND - to);
    return to;
}
__attribute__((used)) static struct { const void *replacement, *replacee; } interpose_mmap __attribute__((section("__DATA,__interpose"))) = { (const void *)tap_mmap, (const void *)mmap };
