//! one volume for Peptide and the games it runs, in Windows' volume mixer.
//!
//! Windows gives every program that makes sound a volume of its own there, by its file: a game shown in Peptide would be
//! listed apart from it, under the game's name. so Peptide opens a sound session of its own as it starts (silent, never
//! played), and what it started (its games, its page) joins that one's group: the mixer lists a group once. which of its
//! sessions it lists is Windows' choice (the lowest process number), so all of them carry Peptide's name and icon. a mixer
//! already open as a game starts lists the game as well until it is opened again, so the levels are kept the same too,
//! whichever is moved. everything here waits on Windows' own word of a change.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use windows::core::{implement, Interface, Ref, Result, BOOL, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionDisconnectReason, AudioSessionState, AudioSessionStateExpired, EDataFlow, ERole, IAudioClient,
    IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents, IAudioSessionEvents_Impl, IAudioSessionManager2,
    IAudioSessionNotification, IAudioSessionNotification_Impl, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
    ISimpleAudioVolume, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, DEVICE_STATE, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

/// marks the changes made here, so they are not taken for the user's
const OURS: GUID = GUID::from_u128(0x7d0c_5f0e_93b4_4a53_8f6b_7065_7074_6964);

enum Said {
    Session,                // a program opened a session, or one ended
    Devices,                // the speakers in use changed
    Level(f32, bool),       // a level was moved, and whether it is muted
    End(Sender<()>),
}
static SAY: OnceLock<Sender<Said>> = OnceLock::new();

pub fn start() {
    let (say, said) = channel();
    if SAY.set(say.clone()).is_err() { return; }
    std::thread::spawn(move || {
        // SAFETY: this thread's own use of COM, for as long as it runs.
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let mut found = found_before();
        let mut mixer = Mixer::open(&say, &mut found);
        while let Ok(first) = said.recv() {
            // (a slider being dragged says a lot at once: the last of it is what counts)
            let (mut look, mut again, mut level, mut end) = (false, false, None, None);
            for s in std::iter::once(first).chain(said.try_iter()) {
                match s {
                    Said::Session => look = true,
                    Said::Devices => again = true,
                    Said::Level(v, mute) => level = Some((v, mute)),
                    Said::End(done) => end = Some(done),
                }
            }
            if let (Ok(m), Some((v, mute))) = (&mixer, level) { m.level(v, mute); }
            if let Some(done) = end {
                if let Ok(m) = &mixer { m.give_back(&found); }
                let _ = std::fs::remove_file(kept());
                let _ = done.send(());
                return;
            }
            // (the list is made anew: what is in it gets its level back first, as a game that ended is not met again)
            if again { if let Ok(m) = &mixer { m.give_back(&found); } drop(mixer); mixer = Mixer::open(&say, &mut found); }
            else if look { if let Ok(m) = &mut mixer { m.look(&say, &mut found); } }
        }
    });
}

/// the levels found on the games, kept in a file while Peptide runs: one that ends without closing gives them back the next
/// time it does
fn kept() -> std::path::PathBuf { crate::trail_engine::session_dir().with_file_name("mixer-levels.json") }
fn found_before() -> HashMap<String, (f32, bool)> { std::fs::read(kept()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }

/// the app is closing, and its games have ended: the games get the levels they had back (Windows keeps a program's level for the next time it runs,
/// and a game is also played without Peptide)
pub fn end() {
    const PATIENCE: std::time::Duration = std::time::Duration::from_millis(500);
    let (done, wait) = channel();
    if SAY.get().is_some_and(|say| say.send(Said::End(done)).is_ok()) { let _ = wait.recv_timeout(PATIENCE); }
}

struct Member { id: String, program: String, mine: bool, control: IAudioSessionControl2, volume: ISimpleAudioVolume, events: IAudioSessionEvents }
impl Drop for Member {
    fn drop(&mut self) {
        // SAFETY: the same handler it was given.
        unsafe { let _ = self.control.UnregisterAudioSessionNotification(&self.events); }
    }
}
struct Mixer {
    group: GUID,
    members: Vec<Member>,
    managers: Vec<(IAudioSessionManager2, IAudioSessionNotification)>,
    devices: IMMDeviceEnumerator,
    watch: IMMNotificationClient,
    /// Peptide's own session lasts as long as this
    own: Option<IAudioClient>,
}
impl Drop for Mixer {
    fn drop(&mut self) {
        // SAFETY: the same handlers they were given.
        unsafe {
            let _ = self.devices.UnregisterEndpointNotificationCallback(&self.watch);
            for (m, on) in &self.managers { let _ = m.UnregisterSessionNotification(on); }
        }
    }
}

impl Mixer {
    fn open(say: &Sender<Said>, found: &mut HashMap<String, (f32, bool)>) -> Result<Mixer> {
        // SAFETY: plain calls on objects made here.
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let watch: IMMNotificationClient = Devices(say.clone()).into();
            devices.RegisterEndpointNotificationCallback(&watch)?;
            let mut mixer = Mixer {
                // (one group for each Peptide running)
                group: GUID::from_u128(OURS.to_u128() ^ u128::from(std::process::id())),
                members: Vec::new(), managers: Vec::new(), own: own_session(&devices).ok(), devices, watch,
            };
            let all = mixer.devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for i in 0..all.GetCount()? {
                let Ok(manager) = all.Item(i).and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) else { continue };
                let on: IAudioSessionNotification = Sessions(say.clone()).into();
                if manager.RegisterSessionNotification(&on).is_ok() { mixer.managers.push((manager, on)); }
            }
            mixer.look(say, found);
            Ok(mixer)
        }
    }

    /// take in the sessions of what Peptide started, and let go of those that ended
    fn look(&mut self, say: &Sender<Said>, found: &mut HashMap<String, (f32, bool)>) {
        // SAFETY: plain calls on objects held here.
        unsafe {
            if self.own.is_none() { self.own = own_session(&self.devices).ok(); }
            // (a game that ended stays: its level can still be given back, and Windows keeps it)
            self.members.retain(|m| !m.mine || m.control.GetState().is_ok_and(|s| s != AudioSessionStateExpired));
            let me = std::process::id();
            let started = crate::game_view::started_by_app();
            let mut new = Vec::new();
            for (manager, _) in &self.managers {
                let Ok(all) = manager.GetSessionEnumerator() else { continue };
                for i in 0..all.GetCount().unwrap_or(0) {
                    let Ok(control) = all.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
                    let pid = control.GetProcessId().unwrap_or(0);
                    if pid != me && !started.contains(&pid) { continue; }
                    let (Ok(id), Ok(program), Ok(volume)) = (control.GetSessionInstanceIdentifier(), control.GetSessionIdentifier(), control.cast::<ISimpleAudioVolume>()) else { continue };
                    let (id, program) = (text(id), text(program));
                    if self.members.iter().any(|m| m.id == id) { continue; }
                    let events: IAudioSessionEvents = Events(say.clone()).into();
                    if control.RegisterAudioSessionNotification(&events).is_err() { continue; }
                    let _ = control.SetGroupingParam(&self.group, &OURS);
                    new.push(Member { id, program, mine: pid == me, control, volume, events });
                }
            }
            for m in &new {
                let _ = m.control.SetDisplayName(&HSTRING::from("Peptide"), &OURS);
                if let Ok(exe) = std::env::current_exe() { let _ = m.control.SetIconPath(&HSTRING::from(exe.as_os_str()), &OURS); }
            }
            let had = found.len();
            for m in new.iter().filter(|m| !m.mine) { if let Some(at) = at(m) { found.entry(m.program.clone()).or_insert(at); } }
            if found.len() != had { if let Ok(b) = serde_json::to_vec(found) { let _ = std::fs::write(kept(), b); } }
            self.members.append(&mut new);
            if let Some((v, mute)) = self.members.iter().find(|m| m.mine).and_then(at) { self.level(v, mute); }
        }
    }

    fn level(&self, v: f32, mute: bool) {
        for m in self.members.iter().filter(|m| at(m) != Some((v, mute))) { set(m, v, mute); }
    }

    fn give_back(&self, found: &HashMap<String, (f32, bool)>) {
        for m in self.members.iter().filter(|m| !m.mine) { if let Some((v, mute)) = found.get(&m.program) { set(m, *v, *mute); } }
    }
}

fn at(m: &Member) -> Option<(f32, bool)> {
    // SAFETY: a plain call on an object held by `m`.
    unsafe { Some((m.volume.GetMasterVolume().ok()?, m.volume.GetMute().ok()?.as_bool())) }
}
fn set(m: &Member, v: f32, mute: bool) {
    // SAFETY: as in `at`.
    unsafe { let _ = m.volume.SetMasterVolume(v, &OURS); let _ = m.volume.SetMute(mute, &OURS); }
}
/// a string Windows made for the caller to free
unsafe fn text(s: windows::core::PWSTR) -> String {
    let out = s.to_string().unwrap_or_default();
    CoTaskMemFree(Some(s.as_ptr() as *const _));
    out
}

/// a session of Peptide's own, on the speakers in use: made ready to play and never played, which is enough to be listed
unsafe fn own_session(devices: &IMMDeviceEnumerator) -> Result<IAudioClient> {
    const TENTH: i64 = 1_000_000;
    let client: IAudioClient = devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
    let format = client.GetMixFormat()?;
    let ready = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, TENTH, 0, format, None);
    CoTaskMemFree(Some(format as *const _));
    ready.map(|()| client)
}

#[implement(IAudioSessionNotification)]
struct Sessions(Sender<Said>);
impl IAudioSessionNotification_Impl for Sessions_Impl {
    fn OnSessionCreated(&self, _new: Ref<'_, IAudioSessionControl>) -> Result<()> { let _ = self.0.send(Said::Session); Ok(()) }
}

#[implement(IAudioSessionEvents)]
struct Events(Sender<Said>);
impl IAudioSessionEvents_Impl for Events_Impl {
    fn OnSimpleVolumeChanged(&self, v: f32, mute: BOOL, by: *const GUID) -> Result<()> {
        // SAFETY: null, or good for this call.
        if unsafe { by.as_ref() } != Some(&OURS) { let _ = self.0.send(Said::Level(v, mute.as_bool())); }
        Ok(())
    }
    fn OnStateChanged(&self, state: AudioSessionState) -> Result<()> { if state == AudioSessionStateExpired { let _ = self.0.send(Said::Session); } Ok(()) }
    fn OnSessionDisconnected(&self, _why: AudioSessionDisconnectReason) -> Result<()> { let _ = self.0.send(Said::Devices); Ok(()) }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> { Ok(()) }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> { Ok(()) }
}

#[implement(IMMNotificationClient)]
struct Devices(Sender<Said>);
impl IMMNotificationClient_Impl for Devices_Impl {
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eConsole { let _ = self.0.send(Said::Devices); }
        Ok(())
    }
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> { let _ = self.0.send(Said::Devices); Ok(()) }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> { Ok(()) }
}
