//! The Fraymakers game the console holds a socket to, as a [`DebugTarget`]. Lines go down the
//! socket and the game's replies stream back through the window's reader, so what the console
//! sends returns nothing here: the reply shows when it arrives.

use std::io::Write;
use std::net::TcpStream;

use anyhow::Result;
use tao::event_loop::EventLoopProxy;

use super::{eval_settle, handle_command, write_wire, Ev, SharedWriter, GUI_EVAL, GUI_HOST};
use crate::debug_target::DebugTarget;
use crate::interpreter::{self, Command, SpawnArgs, Translated};

pub(super) struct FraymakersSocket {
    pub writer: SharedWriter,
    pub proxy: EventLoopProxy<Ev>,
}

impl FraymakersSocket {
    fn stream(&self) -> Option<TcpStream> {
        self.writer.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.try_clone().ok()))
    }

    fn run(&mut self, cmd: &Command) -> Result<String> {
        match interpreter::command_to_wire(cmd) {
            Translated::Wire(w) => {
                if let Ok(mut g) = self.writer.lock() {
                    if let Some(s) = g.as_mut() { write_wire(s, &w); }
                }
                Ok(String::new())
            }
            Translated::Client(c) => Ok(c.trim_end().to_string()),
        }
    }

    /// A line written straight to the game, outside the console's count of answers it is owed:
    /// what the poll asks is routed to the widgets, never the console.
    fn ask(&self, line: &[u8]) {
        if let Ok(mut g) = self.writer.lock() {
            if let Some(s) = g.as_mut() { let _ = s.write_all(line).and_then(|_| s.flush()); }
        }
    }
}

impl DebugTarget for FraymakersSocket {
    fn eval(&mut self, expr: &str) -> Result<String> { self.run(&Command::Eval(expr.to_string())) }
    fn spawn(&mut self, a: &SpawnArgs) -> Result<String> { self.run(&Command::Spawn(a.clone())) }
    fn hold(&mut self, mask: u32) -> Result<String> { self.run(&Command::Hold(mask)) }
    fn speed(&mut self, n: u32) -> Result<String> { self.run(&Command::Speed(n)) }
    fn seq(&mut self, masks: &[u32]) -> Result<String> { self.run(&Command::Seq(masks.to_vec())) }
    fn console(&mut self) -> Result<String> { self.run(&Command::Console) }
    fn add_character(&mut self) -> Result<String> { self.run(&Command::AddCharacter) }
    fn exit(&mut self) -> Result<()> { self.run(&Command::Exit).map(|_| ()) }
    fn load(&mut self) -> Result<String> { self.run(&Command::Load) }
    fn window_owners(&self) -> &'static str { "fraymakers,hl" }

    /// A line goes as the wire line it is, or, for what Peptide runs itself, over the game's
    /// socket with its replies, the way the terminal driver runs it. What it says goes to the page.
    fn send(&mut self, cmd: &str) -> Result<Option<String>> {
        if crate::engine_link::is_host_side(cmd) {
            let Some(mut stream) = self.stream() else {
                let _ = self.proxy.send_event(Ev::Line("SYS:ERR:no game is connected".into()));
                return Ok(None);
            };
            let _one = GUI_HOST.lock();
            eval_settle();
            let (tx, rx) = std::sync::mpsc::channel();
            if let Ok(mut g) = GUI_EVAL.lock() { *g = Some(tx); }
            let said = crate::engine_link::run_host_side(&mut stream, cmd, &rx);
            if let Ok(mut g) = GUI_EVAL.lock() { *g = None; }
            if let Some(lines) = said.filter(|l| !l.is_empty()) { let _ = self.proxy.send_event(Ev::Line(lines.join("\n"))); }
            return Ok(None);
        }
        match interpreter::translate(cmd) {
            Translated::Wire(w) => {
                if w.is_empty() { return Ok(None); }
                if let Ok(mut g) = self.writer.lock() {
                    if let Some(s) = g.as_mut() { write_wire(s, &w); }
                }
            }
            Translated::Client(t) => { let _ = self.proxy.send_event(Ev::Line(format!("SYS:OUT:{}", t.trim_end_matches('\n')))); }
        }
        Ok(None)
    }

    /// asked down the socket; the reader routes the answer to the status widget
    fn match_status(&mut self) -> Result<Option<String>> {
        self.ask(b"e matchStatus()\n");
        Ok(None)
    }

    fn told_feed(&mut self) -> Result<Option<String>> {
        self.ask(b"e toldFeed()\n");
        Ok(None)
    }

    /// the game rips the icon and sends it over the socket, where the reader routes it
    fn char_icon(&mut self, slot: u32) -> Result<Option<String>> {
        handle_command(&format!("e iconFeed({slot})"), &self.writer, &self.proxy);
        Ok(None)
    }

    fn disconnect(&mut self) {
        if let Ok(mut g) = self.writer.lock() {
            if let Some(s) = g.as_mut() { let _ = s.write_all(b"x\n"); let _ = s.flush(); }
            *g = None;
        }
    }

    /// over the socket the console holds, when it holds one
    fn live_play(&mut self, id: &str, animation: &str, respawn: bool) -> Result<String, String> {
        match self.stream() {
            Some(mut s) => super::preview::live_play_over_socket(&mut s, id, animation, respawn),
            None => crate::trail_engine::live_play(id, animation, respawn, None),
        }
    }
}
