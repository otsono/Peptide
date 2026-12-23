//! the page's own processes on Windows (WebView2 runs the page apart from the app). one that ends takes the page with it
//! and leaves the app's window blank, with nothing said: so each end is written to the log, and the loop is told of the
//! ones that take the page.

use super::Ev;
use tao::event_loop::EventLoopProxy;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2ProcessFailedEventArgs2, COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_REASON,
};
use webview2_com::{NavigationCompletedEventHandler, ProcessFailedEventHandler};
use windows::core::Interface;
use wry::WebViewExtWindows;

pub fn watch(webview: &wry::WebView, proxy: EventLoopProxy<Ev>) {
    let died = std::rc::Rc::new(std::cell::Cell::new(false));
    let (died_too, back) = (died.clone(), proxy.clone());
    // SAFETY: plain WebView2 calls on the thread that owns the web view, which calls both handlers on it too.
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else { return };
        let mut token = 0i64;
        let _ = core.add_ProcessFailed(&ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            args.ProcessFailedKind(&mut kind)?;
            let (mut reason, mut code) = (COREWEBVIEW2_PROCESS_FAILED_REASON::default(), 0i32);
            if let Ok(more) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() { let _ = more.Reason(&mut reason); let _ = more.ExitCode(&mut code); }
            eprintln!("peptide: a process of the page ended: kind {}, reason {}, {}", kind.0, reason.0, crate::ui::exit_said(code));
            let gone = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
            if gone || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                died.set(true);
                let _ = proxy.send_event(Ev::PageDied { gone });
            }
            Ok(())
        })), &mut token);
        let _ = core.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |_, _| {
            if died_too.replace(false) { let _ = back.send_event(Ev::PageBack); }
            Ok(())
        })), &mut token);
    }
}
