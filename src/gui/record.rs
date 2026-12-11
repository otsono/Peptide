//! Built-in in-app video recorder (`PEPTIDE_RECORD_MP4=<out.mp4>`).
//!
//! Captures Peptide's `WKWebView` frames paired with the live `game_view`
//! `IOSurface` (when active) without requiring macOS Screen Recording TCC
//! permission or an unlocked desktop, then pipes composited RGBA frames to `ffmpeg`.

use std::path::PathBuf;
use tao::event_loop::EventLoopProxy;

/// Backdrop color matching `crate::game_view::backdrop` `(38, 38, 36)` in RGB.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const BACKDROP: [u8; 4] = [38, 38, 36, 255];

/// Composite optional `game_view` crop underneath a premultiplied-alpha webview RGBA frame.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn composite_frame(
    w: usize,
    h: usize,
    web_rgba: &[u8],
    game: Option<&crate::game_view::Crop>,
) -> Vec<u8> {
    let px_count = w.saturating_mul(h);
    let mut out = vec![0u8; px_count * 4];
    for p in out.as_chunks_mut::<4>().0 {
        *p = BACKDROP;
    }

    if let Some(&(gw, gh, ref grgba, (gx, gy, gpw, gph))) = game {
        let gw = gw as usize;
        let gh = gh as usize;
        if gw > 0 && gh > 0 && gpw >= 1.0 && gph >= 1.0 && grgba.len() >= gw * gh * 4 {
            let x0 = (gx.floor() as isize).max(0) as usize;
            let y0 = (gy.floor() as isize).max(0) as usize;
            let x1 = ((gx + gpw).ceil() as isize).clamp(0, w as isize) as usize;
            let y1 = ((gy + gph).ceil() as isize).clamp(0, h as isize) as usize;
            for y in y0..y1 {
                let sy = ((((y as f64 + 0.5 - gy) / gph) * gh as f64).floor() as isize)
                    .clamp(0, gh as isize - 1) as usize;
                for x in x0..x1 {
                    let sx = ((((x as f64 + 0.5 - gx) / gpw) * gw as f64).floor() as isize)
                        .clamp(0, gw as isize - 1) as usize;
                    let src = (sy * gw + sx) * 4;
                    let dst = (y * w + x) * 4;
                    out[dst] = grgba[src];
                    out[dst + 1] = grgba[src + 1];
                    out[dst + 2] = grgba[src + 2];
                    out[dst + 3] = 255;
                }
            }
        }
    }

    if web_rgba.len() >= px_count * 4 {
        for i in 0..px_count {
            let o = i * 4;
            let sa = web_rgba[o + 3];
            if sa == 0 {
                continue;
            }
            if sa == 255 {
                out[o] = web_rgba[o];
                out[o + 1] = web_rgba[o + 1];
                out[o + 2] = web_rgba[o + 2];
                out[o + 3] = 255;
            } else {
                let inv = (255 - sa) as u16;
                out[o] = web_rgba[o].saturating_add(((out[o] as u16 * inv + 127) / 255) as u8);
                out[o + 1] = web_rgba[o + 1].saturating_add(((out[o + 1] as u16 * inv + 127) / 255) as u8);
                out[o + 2] = web_rgba[o + 2].saturating_add(((out[o + 2] as u16 * inv + 127) / 255) as u8);
                out[o + 3] = 255;
            }
        }
    }

    out
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use std::ffi::c_void;
    use std::io::{BufWriter, Write};
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        w: f64,
        h: f64,
    }
    // SAFETY: mirrors AppKit's NSSize / CGSize (two f64 fields).
    unsafe impl objc2::Encode for CGSize {
        const ENCODING: objc2::Encoding =
            objc2::Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGImageGetWidth(img: *const c_void) -> usize;
        fn CGImageGetHeight(img: *const c_void) -> usize;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRetain(cf: *const c_void) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    struct RawFrame {
        cg_ptr: usize,
        shrink: usize,
        game: Option<crate::game_view::Crop>,
    }

    struct FfmpegPipe {
        child: Child,
        stdin: BufWriter<ChildStdin>,
        w: usize,
        h: usize,
    }

    impl FfmpegPipe {
        fn open(out_path: &std::path::Path, w: usize, h: usize) -> Option<Self> {
            if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                let _ = std::fs::create_dir_all(parent);
            }
            let size = format!("{w}x{h}");
            let mut cmd = Command::new("ffmpeg");
            cmd.args([
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-s",
                &size,
                "-use_wallclock_as_timestamps",
                "1",
                "-i",
                "pipe:0",
                "-fps_mode",
                "vfr",
                "-vf",
                "setpts=PTS-STARTPTS,scale=trunc(iw/2)*2:trunc(ih/2)*2",
                "-c:v",
                "libx264",
                "-preset",
                "fast",
                "-crf",
                "22",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ])
            .arg(out_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("recorder: failed to spawn ffmpeg: {e}");
                    return None;
                }
            };
            let stdin = child.stdin.take()?;
            Some(Self {
                child,
                stdin: BufWriter::with_capacity(w * h * 4, stdin),
                w,
                h,
            })
        }

        fn write_frame(&mut self, w: usize, h: usize, rgba: &[u8]) -> bool {
            let need = self.w * self.h * 4;
            let write_ok = if w == self.w && h == self.h && rgba.len() >= need {
                self.stdin.write_all(&rgba[..need])
            } else {
                // Keep exact stream geometry if window size changes slightly mid-capture.
                let mut fitted = vec![0u8; need];
                for p in fitted.as_chunks_mut::<4>().0 {
                    *p = BACKDROP;
                }
                let copy_w = w.min(self.w);
                let copy_h = h.min(self.h);
                for y in 0..copy_h {
                    let src_off = y * w * 4;
                    let dst_off = y * self.w * 4;
                    if src_off + copy_w * 4 <= rgba.len() {
                        fitted[dst_off..dst_off + copy_w * 4]
                            .copy_from_slice(&rgba[src_off..src_off + copy_w * 4]);
                    }
                }
                self.stdin.write_all(&fitted)
            };
            write_ok.is_ok()
        }

        fn close(mut self, out_path: &std::path::Path, written: usize) {
            let _ = self.stdin.flush();
            drop(self.stdin);
            match self.child.wait_with_output() {
                Ok(out) if out.status.success() => {
                    eprintln!("recorder: wrote {written} frames to {}", out_path.display());
                }
                Ok(out) => {
                    let msg = String::from_utf8_lossy(&out.stderr);
                    eprintln!(
                        "recorder: ffmpeg exited with {} ({written} frames): {}",
                        out.status,
                        msg.trim()
                    );
                }
                Err(e) => eprintln!("recorder: ffmpeg wait failed: {e}"),
            }
        }
    }

    pub struct Recorder {
        active: Arc<AtomicBool>,
        in_flight: Arc<AtomicBool>,
        tx: Option<mpsc::SyncSender<RawFrame>>,
        ticker: Option<JoinHandle<()>>,
        worker: Option<JoinHandle<()>>,
    }

    impl Recorder {
        pub fn start(
            out_path: PathBuf,
            fps: u32,
            proxy: EventLoopProxy<crate::gui::Ev>,
        ) -> Option<Self> {
            let active = Arc::new(AtomicBool::new(true));
            let in_flight = Arc::new(AtomicBool::new(false));
            let (tx, rx) = mpsc::sync_channel::<RawFrame>(4);

            let worker_path = out_path.clone();
            let worker = thread::spawn(move || {
                let mut pipe: Option<FfmpegPipe> = None;
                let mut written = 0usize;
                let mut failed = false;
                for frame in rx {
                    // SAFETY: cg_ptr was CFRetain'd on the main thread before sending here.
                    let shot = unsafe {
                        let ptr = frame.cg_ptr as *const c_void;
                        let r = crate::lens::rgba_of(ptr, frame.shrink);
                        CFRelease(ptr);
                        r
                    };
                    let Some((w, h, web_rgba)) = shot else { continue };
                    if failed {
                        continue;
                    }
                    let rgba = composite_frame(w as usize, h as usize, &web_rgba, frame.game.as_ref());
                    if pipe.is_none() {
                        pipe = FfmpegPipe::open(&worker_path, w as usize, h as usize);
                        if pipe.is_none() {
                            failed = true;
                            continue;
                        }
                    }
                    if let Some(p) = pipe.as_mut() {
                        if p.write_frame(w as usize, h as usize, &rgba) {
                            written += 1;
                        } else {
                            failed = true;
                        }
                    }
                }
                if let Some(p) = pipe {
                    p.close(&worker_path, written);
                } else {
                    eprintln!("recorder: stopped with 0 frames captured for {}", worker_path.display());
                }
            });

            // (paced on the clock, not on a game's frames: what is recorded is the app's own window, which has no frame
            // count to wait on, and a frame is taken at a steady rate whether a game runs or not)
            let tick_active = active.clone();
            let interval = Duration::from_millis((1000 / fps.clamp(1, 30)) as u64);
            let ticker = thread::spawn(move || {
                while tick_active.load(Ordering::Relaxed) {
                    if proxy.send_event(crate::gui::Ev::RecordTick).is_err() {
                        break;
                    }
                    thread::sleep(interval);
                }
            });

            eprintln!("recorder: armed at {} fps -> {}", fps.clamp(1, 30), out_path.display());
            Some(Self {
                active,
                in_flight,
                tx: Some(tx),
                ticker: Some(ticker),
                worker: Some(worker),
            })
        }

        pub fn capture_frame(&self, webview: &wry::WebView) {
            use wry::WebViewExtMacOS;
            if !self.active.load(Ordering::Relaxed) {
                return;
            }
            if self
                .in_flight
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                return;
            }
            let Some(tx) = self.tx.as_ref().cloned() else {
                self.in_flight.store(false, Ordering::SeqCst);
                return;
            };
            let in_flight = self.in_flight.clone();
            let wv = webview.webview();
            let block = block2::RcBlock::new(move |image: *mut AnyObject, err: *mut AnyObject| {
                let mut sent = false;
                if err.is_null() && !image.is_null() {
                    // SAFETY: WebKit invokes this completion handler on the main thread with a live NSImage.
                    unsafe {
                        let cg: *const c_void = msg_send![
                            image,
                            CGImageForProposedRect: std::ptr::null_mut::<c_void>(),
                            context: std::ptr::null_mut::<AnyObject>(),
                            hints: std::ptr::null_mut::<AnyObject>()
                        ];
                        if !cg.is_null() {
                            let pt: CGSize = msg_send![image, size];
                            let raw_w = CGImageGetWidth(cg);
                            let raw_h = CGImageGetHeight(cg);
                            let shrink = if pt.w > 0.0 {
                                (raw_w as f64 / pt.w).round().max(1.0) as usize
                            } else {
                                1
                            };
                            let lw = (raw_w / shrink.max(1)) as f64;
                            let lh = (raw_h / shrink.max(1)) as f64;
                            let game = if lw > 0.0 && lh > 0.0 {
                                crate::game_view::crop((0.0, 0.0, lw, lh), (lw.max(lh) as usize) * 2)
                            } else {
                                None
                            };
                            let retained = CFRetain(cg) as usize;
                            if tx
                                .try_send(RawFrame {
                                    cg_ptr: retained,
                                    shrink,
                                    game,
                                })
                                .is_err()
                            {
                                CFRelease(retained as *const c_void);
                            } else {
                                sent = true;
                            }
                        }
                    }
                }
                let _ = sent;
                in_flight.store(false, Ordering::SeqCst);
            });
            // SAFETY: main-thread WKWebView call with nil configuration captures the visible view.
            unsafe {
                let _: () = msg_send![
                    &*wv,
                    takeSnapshotWithConfiguration: std::ptr::null_mut::<AnyObject>(),
                    completionHandler: &*block
                ];
            }
        }

        pub fn finish(&mut self) {
            if !self.active.swap(false, Ordering::SeqCst) {
                return;
            }
            if let Some(t) = self.ticker.take() {
                let _ = t.join();
            }
            self.tx.take();
            if let Some(w) = self.worker.take() {
                let _ = w.join();
            }
        }
    }

    impl Drop for Recorder {
        fn drop(&mut self) {
            self.finish();
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;

    pub struct Recorder;

    impl Recorder {
        pub fn start(
            _out_path: PathBuf,
            _fps: u32,
            _proxy: EventLoopProxy<crate::gui::Ev>,
        ) -> Option<Self> {
            eprintln!("recorder: PEPTIDE_RECORD_MP4 is currently supported on macOS only");
            None
        }
        pub fn capture_frame(&self, _webview: &wry::WebView) {}
        pub fn finish(&mut self) {}
    }
}

pub use imp::Recorder;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_renders_game_through_transparent_cutout_and_blends_ui() {
        // 4x2 canvas:
        // top row: x=0 opaque red UI, x=1 transparent cutout, x=2..3 translucent black UI over game
        // bottom row: transparent cutout outside game rect -> shows BACKDROP
        let (w, h) = (4, 2);
        let mut web = vec![0u8; w * h * 4];
        // (0,0) opaque red
        web[0..4].copy_from_slice(&[200, 10, 20, 255]);
        // (1,0) transparent hole (0,0,0,0)
        // (2,0) 50% premultiplied white glass over game: [100, 100, 100, 128]
        web[8..12].copy_from_slice(&[100, 100, 100, 128]);
        // (3,0) opaque blue UI
        web[12..16].copy_from_slice(&[0, 50, 220, 255]);

        // 2x1 green game frame mapped to x=1..3, y=0..1 -> (1,0) and (2,0)
        let game_px = vec![0, 200, 0, 255, 0, 100, 0, 255];
        let game: crate::game_view::Crop = (2, 1, game_px, (1.0, 0.0, 2.0, 1.0));

        let out = composite_frame(w, h, &web, Some(&game));
        assert_eq!(&out[0..4], &[200, 10, 20, 255], "opaque UI overwrites backdrop");
        assert_eq!(&out[4..8], &[0, 200, 0, 255], "transparent hole reveals game pixel");
        // (2,0): web=[100,100,100,128] over game=[0,100,0,255]; inv=127 -> g = 100 + (100*127+127)/255 = 150
        assert_eq!(&out[8..12], &[100, 150, 100, 255], "translucent UI blends over game");
        assert_eq!(&out[12..16], &[0, 50, 220, 255], "opaque UI covers game edge");
        assert_eq!(&out[16..20], &BACKDROP, "transparent area outside game shows backdrop");
    }
}
