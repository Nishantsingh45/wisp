//! The tray app. The main thread has the windows, hotkey and paste; a worker thread recognizes; each recording has a
//! short-lived capture thread.
#![windows_subsystem = "windows"]

mod overlay;

use std::{
    cell::RefCell,
    collections::VecDeque,
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
    ptr,
    sync::{
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

use overlay::Overlay;
use windows_sys::{
    w,
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};
use wisp_lib::{
    audio::Recording,
    autostart,
    config::{self, Config},
    engine::{Audio, Dictation, Engine},
    hotkey,
    icons::{self, TrayStatus},
    inject, log, mem,
    words::{self, Words},
};

const CLASS: *const u16 = w!("Wisp");
const WM_TRAY: u32 = WM_APP + 1;
const WM_WORKER: u32 = WM_APP + 2;
const TIMER_KEY: usize = 1;
const TIMER_HIDE: usize = 2;
const MENU_QUIT: usize = 1;
const MENU_WORDS: usize = 2;
const MENU_STARTUP: usize = 3;
const MENU_LANG: usize = 100;

struct Job {
    id: u64,
    pack: PathBuf,
    lang: String,
    audio: Receiver<Audio>,
}

/// What the worker has for the main thread.
#[derive(Default)]
struct News {
    /// The newest text of the job being recognized.
    live: Option<(u64, String)>,
    done: VecDeque<(u64, Result<Dictation, String>)>,
}

struct App {
    hwnd: HWND,
    overlay: Overlay,
    icons: [(TrayStatus, HICON); 4],
    config: Config,
    langs: Vec<(String, PathBuf)>,
    key: u32,
    jobs: Sender<Job>,
    news: Arc<Mutex<News>>,
    recording: Option<Recording>,
    /// Id of the newest recording, and how many are not finished.
    last_id: u64,
    pending: usize,
    taskbar_created: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn main() {
    log::init();
    if let Err(e) = run() {
        log::write(&format!("cannot start: {e}"));
        let text: Vec<u16> = e.encode_utf16().chain([0]).collect();
        // SAFETY: null-terminated strings.
        unsafe { MessageBoxW(ptr::null_mut(), text.as_ptr(), w!("Wisp"), MB_ICONERROR | MB_SETFOREGROUND) };
    }
}

fn run() -> Result<(), String> {
    // SAFETY: plain Win32 calls with valid, null-terminated names and structs that outlive them.
    unsafe {
        CreateMutexW(ptr::null(), 0, w!("Local\\wisp"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Err("Wisp is already running. Look for its icon near the clock.".into());
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mut config = Config::load();
        let models = config::models_dir();
        let langs = config::languages(&models);
        if langs.is_empty() || !models.join("silero_vad.onnx").is_file() {
            return Err(format!("No speech model found in {}.\n\nRun scripts\\download-models.ps1.", models.display()));
        }
        if !langs.iter().any(|(l, _)| *l == config.language) {
            log::write(&format!("no pack for language {:?}, using {:?}", config.language, langs[0].0));
            config.language = langs[0].0.clone();
        }
        let (mods, key) = hotkey::parse(&config.hotkey).ok_or(format!("Bad hotkey in the settings: {}", config.hotkey))?;

        let instance = GetModuleHandleW(ptr::null());
        let class = WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: instance, lpszClassName: CLASS, ..std::mem::zeroed() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, CLASS, WS_POPUP, 0, 0, 0, 0, ptr::null_mut(), ptr::null_mut(), instance, ptr::null());
        if hwnd.is_null() {
            return Err("Cannot create a window.".into());
        }
        if RegisterHotKey(hwnd, 1, mods, key) == 0 {
            return Err(format!("The hotkey {} is used by another program (is an older Wisp running?).\n\nQuit that program, or change the hotkey in {}.", config.hotkey, Config::path().unwrap_or_default().display()));
        }

        let news = Arc::new(Mutex::new(News::default()));
        let (jobs, job_rx) = channel();
        let engine = Engine::new(models, config.threads);
        let (to, idle, window) = (news.clone(), config.unload_after_secs, hwnd as usize);
        thread::Builder::new().name("worker".into()).spawn(move || worker(engine, &job_rx, &to, idle, window)).map_err(|e| e.to_string())?;

        let all = [TrayStatus::Idle, TrayStatus::Recording, TrayStatus::Transcribing, TrayStatus::Error];
        log::write(&format!("started: hotkey={} language={} threads={} {}", config.hotkey, config.language, config.threads, mem::text()));
        let app = App {
            hwnd,
            overlay: Overlay::new(CLASS, instance),
            icons: all.map(|s| (s, make_icon(s, instance))),
            config,
            langs,
            key,
            jobs,
            news,
            recording: None,
            last_id: 0,
            pending: 0,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        app.tray(NIM_ADD, TrayStatus::Idle);
        APP.set(Some(app));

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
        if let Some(app) = APP.take() {
            app.tray(NIM_DELETE, TrayStatus::Idle);
        }
        log::write("quit");
    }
    Ok(())
}

fn worker(mut engine: Engine, jobs: &Receiver<Job>, news: &Mutex<News>, idle_secs: u64, window: usize) {
    // SAFETY: posting to a window that may be gone only fails.
    let wake = || unsafe { PostMessageW(window as HWND, WM_WORKER, 0, 0) };
    loop {
        let job = if engine.is_loaded() && idle_secs > 0 {
            match jobs.recv_timeout(Duration::from_secs(idle_secs)) {
                Ok(j) => j,
                Err(RecvTimeoutError::Timeout) => {
                    engine.unload();
                    log::write(&format!("model unloaded: {}", mem::text()));
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match jobs.recv() {
                Ok(j) => j,
                Err(_) => return,
            }
        };
        let words = Words::load(); // every time: edits need no restart
        if words.phrases.len() > words::MAX {
            log::write(&format!("words.txt has {} words, only the first {} are favored", words.phrases.len(), words::MAX));
        }
        let show = |text: &str| {
            news.lock().unwrap().live = Some((job.id, text.to_string()));
            wake();
        };
        // a bug in the recognizer costs one dictation, not the app
        let r = catch_unwind(AssertUnwindSafe(|| engine.dictate(&job.pack, &job.lang, &words, &job.audio, show))).unwrap_or_else(|_| {
            engine.unload();
            Err("Speech recognition failed. Please try again.".into())
        });
        match &r {
            Ok(d) => log::write(&format!("dictated: language={} audio_ms={} wait_ms={} chars={} {}", job.lang, d.audio.as_millis(), d.wait.as_millis(), d.text.chars().count(), mem::text())),
            Err(e) => log::write(&format!("failed: {e}")),
        }
        news.lock().unwrap().done.push_back((job.id, r));
        wake();
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // try_borrow: a call below can bring a message for this window back in before it returns (the menu's own message
    // loop does); such a message gets the default handling
    let handled = APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(|app| app.message(hwnd, msg, wp, lp))));
    match handled {
        Some(After::Done) => 0,
        Some(After::Menu) => {
            menu(hwnd);
            0
        }
        // SAFETY: the arguments Windows gave.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

enum After {
    Done,
    /// Open the tray menu once the app is no longer borrowed.
    Menu,
    Default,
}

impl App {
    fn message(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> After {
        match msg {
            WM_PAINT if hwnd == self.overlay.hwnd => self.overlay.paint(),
            WM_HOTKEY => self.start(),
            // SAFETY: no memory involved.
            WM_TIMER if wp == TIMER_KEY => unsafe {
                if GetAsyncKeyState(self.key as i32) >= 0 {
                    self.stop();
                }
            },
            WM_TIMER if wp == TIMER_HIDE => {
                // SAFETY: own window.
                unsafe { KillTimer(self.hwnd, TIMER_HIDE) };
                if self.pending == 0 {
                    self.overlay.hide();
                    self.tray(NIM_MODIFY, TrayStatus::Idle);
                }
            }
            WM_WORKER => self.news(),
            WM_TRAY if matches!(lp as u32, WM_RBUTTONUP | WM_LBUTTONUP) => return After::Menu,
            // Explorer restarted: the icon is gone
            m if m == self.taskbar_created => self.tray(NIM_ADD, self.status()),
            _ => return After::Default,
        }
        After::Done
    }

    fn status(&self) -> TrayStatus {
        match (&self.recording, self.pending) {
            (Some(_), _) => TrayStatus::Recording,
            (None, 0) => TrayStatus::Idle,
            _ => TrayStatus::Transcribing,
        }
    }

    fn start(&mut self) {
        if self.recording.is_some() {
            return;
        }
        let Some((lang, pack)) = self.langs.iter().find(|(l, _)| *l == self.config.language).cloned() else { return };
        match Recording::start() {
            Ok((rec, audio)) => {
                self.recording = Some(rec);
                self.last_id += 1;
                self.pending += 1;
                let _ = self.jobs.send(Job { id: self.last_id, pack, lang, audio });
                // SAFETY: own window.
                unsafe {
                    KillTimer(self.hwnd, TIMER_HIDE);
                    SetTimer(self.hwnd, TIMER_KEY, 15, None);
                }
                self.overlay.show(TrayStatus::Idle, ""); // "Listening" once audio arrives: opening a microphone takes a moment
                self.tray(NIM_MODIFY, TrayStatus::Recording);
            }
            Err(e) => self.error(&format!("Cannot start recording: {e}")),
        }
    }

    fn stop(&mut self) {
        // SAFETY: own window.
        unsafe { KillTimer(self.hwnd, TIMER_KEY) };
        if let Some(r) = self.recording.take() {
            r.stop();
            if self.pending > 0 {
                self.tray(NIM_MODIFY, TrayStatus::Transcribing);
                self.overlay.set_status(TrayStatus::Transcribing);
            }
        }
    }

    fn news(&mut self) {
        let News { live, done } = std::mem::take(&mut *self.news.lock().unwrap());
        if let Some((id, text)) = live {
            if id == self.last_id && self.pending > 0 {
                let text = if text.is_empty() || !self.config.show_live_text { "Listening\u{2026}" } else { &text };
                self.overlay.update(self.status(), text);
            }
        }
        for (id, result) in done {
            self.pending -= 1;
            if id == self.last_id {
                self.stop(); // still recording only if the microphone or the recognizer failed
            }
            let result = result.and_then(|d| if d.text.is_empty() { Ok(()) } else { inject::paste(self.hwnd, &d.text) });
            match result {
                Err(e) => self.error(&e),
                Ok(()) if self.pending == 0 => {
                    self.overlay.hide();
                    self.tray(NIM_MODIFY, TrayStatus::Idle);
                }
                Ok(()) => {}
            }
        }
    }

    /// Shown for a few seconds.
    fn error(&mut self, e: &str) {
        log::write(e);
        if self.recording.is_none() {
            self.overlay.show(TrayStatus::Error, e);
            self.tray(NIM_MODIFY, TrayStatus::Error);
            // SAFETY: own window.
            unsafe { SetTimer(self.hwnd, TIMER_HIDE, 5000, None) };
        }
    }

    fn tray(&self, action: NOTIFY_ICON_MESSAGE, status: TrayStatus) {
        // SAFETY: a zeroed NOTIFYICONDATAW is valid; the tip is shorter than its buffer.
        unsafe {
            let mut d: NOTIFYICONDATAW = std::mem::zeroed();
            d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            d.hWnd = self.hwnd;
            d.uID = 1;
            d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            d.uCallbackMessage = WM_TRAY;
            d.hIcon = self.icons.iter().find(|(s, _)| *s == status).map_or(ptr::null_mut(), |(_, i)| *i);
            let tip = format!("Wisp: hold {} and speak ({})", self.config.hotkey, config::language_name(&self.config.language));
            let n = d.szTip.len() - 1;
            for (to, c) in d.szTip[..n].iter_mut().zip(tip.encode_utf16()) {
                *to = c;
            }
            Shell_NotifyIconW(action, &d);
        }
    }

    fn set_language(&mut self, i: usize) {
        if let Some((l, _)) = self.langs.get(i) {
            self.config.language = l.clone();
            self.config.save();
            self.tray(NIM_MODIFY, self.status());
        }
    }
}

/// The word list, in the user's text editor.
fn open_words() -> Result<(), String> {
    let path: Vec<u16> = words::create()?.display().to_string().encode_utf16().chain([0]).collect();
    // SAFETY: null-terminated strings.
    let r = unsafe { ShellExecuteW(ptr::null_mut(), w!("open"), path.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) };
    if r as usize > 32 { Ok(()) } else { Err("Cannot open words.txt.".into()) }
}

/// The tray menu: the installed languages, the settings and Quit. Runs its own message loop, so the app must not be borrowed.
fn menu(hwnd: HWND) {
    let items: Vec<(String, bool)> = APP.with_borrow(|a| a.as_ref().map_or(Vec::new(), |a| a.langs.iter().map(|(l, _)| (config::language_name(l).to_string(), *l == a.config.language)).collect()));
    let startup = autostart::is_on();
    // SAFETY: null-terminated labels that outlive the calls that copy them; the menu is destroyed after use.
    let chosen = unsafe {
        let m = CreatePopupMenu();
        for (i, (name, on)) in items.iter().enumerate() {
            let label: Vec<u16> = name.encode_utf16().chain([0]).collect();
            AppendMenuW(m, if *on { MF_CHECKED } else { 0 }, MENU_LANG + i, label.as_ptr());
        }
        AppendMenuW(m, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(m, 0, MENU_WORDS, w!("Custom words\u{2026}"));
        AppendMenuW(m, if startup { MF_CHECKED } else { 0 }, MENU_STARTUP, w!("Start with Windows"));
        AppendMenuW(m, MF_SEPARATOR, 0, ptr::null());
        AppendMenuW(m, 0, MENU_QUIT, w!("Quit"));
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd); // else the menu stays open when clicking elsewhere
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, ptr::null());
        DestroyMenu(m);
        c as usize
    };
    let result = match chosen {
        MENU_WORDS => open_words(),
        MENU_STARTUP => autostart::set(!startup),
        _ => Ok(()),
    };
    if let Err(e) = result {
        APP.with_borrow_mut(|a| a.iter_mut().for_each(|a| a.error(&e)));
    }
    match chosen {
        // SAFETY: ends the message loop of this thread.
        MENU_QUIT => unsafe { PostQuitMessage(0) },
        c if c >= MENU_LANG => APP.with_borrow_mut(|a| {
            if let Some(a) = a {
                a.set_language(c - MENU_LANG);
            }
        }),
        _ => {}
    }
}

fn make_icon(s: TrayStatus, instance: HINSTANCE) -> HICON {
    let mut px = icons::render(s);
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2); // RGBA to BGRA
    }
    let n = icons::ICON_SIZE as i32;
    let mask = vec![0u8; (n * n / 8) as usize];
    // SAFETY: both bitmaps have the size given: 1 and 32 bits per pixel.
    unsafe { CreateIcon(instance, n, n, 1, 32, mask.as_ptr(), px.as_ptr()) }
}
