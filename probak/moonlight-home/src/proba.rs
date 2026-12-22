use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_BROWSER_BACK, VK_BROWSER_HOME, VK_DOWN, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN,
    VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIM_TYPEHID, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_HOME: u32 = WM_APP + 1;
const TIMER_ID: usize = 1;
/// Ennyi idő után újra megkérjük a Moonlightot, hogy álljon le.
const CLOSE_RETRY: Duration = Duration::from_millis(500);
/// Ennyi idő után kényszerítve állítjuk le.
const CLOSE_LIMIT: Duration = Duration::from_secs(10);

const USAGE: &str = "\
Használat:
  moonlight-home-proba billentyuk
      Kiírja, milyen kódot küld egy gomb, a kattintásokat is. Kilépés: Ctrl+C.

  moonlight-home-proba indit <gép> <játék> [kapcsolók]
      --moonlight <útvonal>        a Moonlight.exe helye
      --home <gomb>                browser_home (alap), home, vagy kód, például 0xAC
      --capture <mód>              never (alap), fullscreen vagy always
      --display-mode <mód>         borderless (alap), fullscreen vagy windowed
      --quit-after                 kilépéskor a játékot is bezárja a játékos gépen";

// A hook függvény nem kap saját adatot, ezért ezek globálisak.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static HOME_VK: AtomicU32 = AtomicU32::new(0);
static HOME_HELD: AtomicBool = AtomicBool::new(false);

struct Running {
    child: Child,
    started: Instant,
    windows: Vec<String>,
    /// Mikor nyomták meg a Home gombot, és mikor ment ki az utolsó WM_CLOSE.
    home_at: Option<Instant>,
    close_sent: Option<Instant>,
    killed: bool,
}

struct State {
    exe: PathBuf,
    args: Vec<String>,
    log: Option<File>,
    begin: Instant,
    running: Option<Running>,
    status: String,
    starts: u32,
    returns: u32,
    focused: u32,
    killed: u32,
    slowest: Duration,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

impl State {
    fn log(&mut self, text: &str) {
        let line = format!("[{:9.3}] {text}", self.begin.elapsed().as_secs_f64());
        println!("{line}");
        if let Some(file) = &mut self.log {
            let _ = writeln!(file, "{line}");
        }
    }
}

/// Rövid hozzáférés az állapothoz. Közben tilos olyan Windows hívás,
/// ami üzenetet küld a saját ablaknak, mert az újra ide jutna.
fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

fn log(text: &str) {
    with_state(|s| s.log(text));
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("billentyuk") => show_keys(),
        Some("indit") => match parse(&args[1..]) {
            Ok((state, home)) => launcher(state, home),
            Err(error) => {
                eprintln!("Hiba: {error}\n\n{USAGE}");
                2
            }
        },
        _ => {
            println!("{USAGE}");
            2
        }
    }
}

fn parse(args: &[String]) -> Result<(State, u32), String> {
    let mut positional = Vec::new();
    let mut exe = None;
    let mut home = u32::from(VK_BROWSER_HOME);
    let mut capture = "never".to_string();
    let mut display = "borderless".to_string();
    let mut quit_after = false;

    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{arg} után érték kell"));
        match arg.as_str() {
            "--moonlight" => exe = Some(PathBuf::from(value()?)),
            "--home" => home = parse_key(&value()?)?,
            "--capture" => capture = value()?,
            "--display-mode" => display = value()?,
            "--quit-after" => quit_after = true,
            other if other.starts_with("--") => {
                return Err(format!("ismeretlen kapcsoló: {other}"));
            }
            _ => positional.push(arg.clone()),
        }
    }
    let [host, app] = positional.as_slice() else {
        return Err("a gép és a játék neve kell. A szóközös nevet tedd idézőjelbe".into());
    };
    let exe = match exe {
        Some(path) => path,
        None => default_moonlight(),
    };
    if !exe.is_file() {
        return Err(format!(
            "nincs meg a Moonlight itt: {}. Add meg a helyét a --moonlight kapcsolóval",
            exe.display()
        ));
    }

    let quit = if quit_after {
        "--quit-after"
    } else {
        "--no-quit-after"
    };
    let state = State {
        exe,
        args: [
            "stream",
            host,
            app,
            "--display-mode",
            &display,
            "--capture-system-keys",
            &capture,
            quit,
        ]
        .map(String::from)
        .to_vec(),
        log: None,
        begin: Instant::now(),
        running: None,
        status: "OK: start    Esc: exit".into(),
        starts: 0,
        returns: 0,
        focused: 0,
        killed: 0,
        slowest: Duration::ZERO,
    };
    Ok((state, home))
}

fn default_moonlight() -> PathBuf {
    let base = std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
    PathBuf::from(base)
        .join("Moonlight Game Streaming")
        .join("Moonlight.exe")
}

fn parse_key(text: &str) -> Result<u32, String> {
    let lower = text.to_lowercase();
    let code = match lower.as_str() {
        "browser_home" => Some(u32::from(VK_BROWSER_HOME)),
        "home" => Some(u32::from(VK_HOME)),
        other => match other.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => other.parse().ok(),
        },
    };
    code.filter(|c| (1..=254).contains(c))
        .ok_or(format!("ismeretlen gomb: {text}"))
}

// ---------------------------------------------------------------- gombkódok

unsafe extern "system" fn print_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            let key = &*(lparam as *const KBDLLHOOKSTRUCT);
            let note = match key.vkCode as u16 {
                VK_BROWSER_HOME => "  (browser_home)",
                VK_BROWSER_BACK => "  (browser_back)",
                VK_HOME => "  (home)",
                VK_ESCAPE => "  (esc)",
                VK_BACK => "  (backspace)",
                VK_RETURN => "  (enter)",
                VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN => "  (nyíl)",
                _ => "",
            };
            println!(
                "kód: 0x{:02X}  scan: 0x{:02X}{note}",
                key.vkCode, key.scanCode
            );
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

/// Az air mouse távirányítók egyes gombjai kattintásként érkeznek.
unsafe extern "system" fn print_click(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            match wparam as u32 {
                WM_LBUTTONDOWN => println!("egér: bal kattintás"),
                WM_RBUTTONDOWN => println!("egér: jobb kattintás"),
                WM_MBUTTONDOWN => println!("egér: középső kattintás"),
                WM_XBUTTONDOWN => println!("egér: oldalsó gomb"),
                _ => {}
            }
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

fn show_keys() -> i32 {
    println!("Nyomd meg a távirányító gombjait. Kilépés: Ctrl+C, vagy zárd be az ablakot.");
    println!("Semmi nem kerül fájlba. Közben ne írj be jelszót.\n");
    unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(print_key), GetModuleHandleW(null()), 0);
        if hook.is_null() {
            eprintln!(
                "Nem sikerült figyelni a billentyűzetet: {}",
                std::io::Error::last_os_error()
            );
            return 1;
        }
        let clicks = SetWindowsHookExW(WH_MOUSE_LL, Some(print_click), GetModuleHandleW(null()), 0);
        if clicks.is_null() {
            eprintln!("A kattintások most nem látszanak.");
        }
        if !watch_hid() {
            eprintln!("A HID gombok most nem látszanak.");
        }
        message_loop();
    }
    0
}

/// A távirányító némelyik gombja nem billentyű, hanem HID jelentés: médiagomb
/// (0x0C lap) vagy bekapcsológomb (0x80). Ezeket a hook nem látja.
fn watch_hid() -> bool {
    let class = wide("MoonlightHomeHid");
    unsafe {
        let instance = GetModuleHandleW(null());
        let info = WNDCLASSW {
            lpfnWndProc: Some(print_hid),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&info);
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            instance,
            null(),
        );
        let devices = [(0x0C, 0x01), (0x01, 0x80)].map(|(page, usage)| RAWINPUTDEVICE {
            usUsagePage: page,
            usUsage: usage,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: window,
        });
        !window.is_null()
            && RegisterRawInputDevices(
                devices.as_ptr(),
                devices.len() as u32,
                size_of::<RAWINPUTDEVICE>() as u32,
            ) != 0
    }
}

unsafe extern "system" fn print_hid(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if message == WM_INPUT {
            // u64: a RAWINPUT igazítása miatt.
            let mut data = [0u64; 64];
            let mut size = size_of_val(&data) as u32;
            let header = size_of::<RAWINPUTHEADER>();
            let read = GetRawInputData(
                lparam as HRAWINPUT,
                RID_INPUT,
                data.as_mut_ptr().cast(),
                &mut size,
                header as u32,
            );
            if read != u32::MAX {
                let raw = &*data.as_ptr().cast::<RAWINPUT>();
                if raw.header.dwType == RIM_TYPEHID {
                    let hid = &raw.data.hid;
                    let start = (&raw const hid.bRawData).cast::<u8>();
                    let offset = start.offset_from(data.as_ptr().cast::<u8>()) as usize;
                    let length = (hid.dwSizeHid as usize).saturating_mul(hid.dwCount as usize);
                    let length = length.min((read as usize).saturating_sub(offset));
                    let bytes: Vec<String> = std::slice::from_raw_parts(start, length)
                        .iter()
                        .map(|byte| format!("{byte:02X}"))
                        .collect();
                    println!("HID jelentés: {}", bytes.join(" "));
                }
            }
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

unsafe fn message_loop() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

// ------------------------------------------------------------- indító ablak

/// Elkapja a Home gombot, bármelyik ablak van elöl. A Windows lassú hook
/// esetén kihagyja a hívást, ezért itt csak egy üzenetet küldünk tovább.
unsafe extern "system" fn catch_home(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let key = &*(lparam as *const KBDLLHOOKSTRUCT);
            if key.vkCode == HOME_VK.load(Ordering::Relaxed) {
                if key.flags & LLKHF_UP != 0 {
                    // Ha a lenyomást nem mi kaptuk el, a felengedést se nyeljük le.
                    if HOME_HELD.swap(false, Ordering::Relaxed) {
                        return 1;
                    }
                } else {
                    if !HOME_HELD.swap(true, Ordering::Relaxed) {
                        PostMessageW(WINDOW.load(Ordering::Relaxed) as HWND, WM_HOME, 0, 0);
                    }
                    return 1;
                }
            }
        }
        CallNextHookEx(null_mut(), code, wparam, lparam)
    }
}

fn launcher(mut state: State, home: u32) -> i32 {
    state.log = match File::create("naplo.txt") {
        Ok(file) => Some(file),
        Err(error) => {
            eprintln!("A naplo.txt nem írható: {error}");
            None
        }
    };
    state.log(&format!("Home gomb kódja: 0x{home:02X}"));
    // A gép neve és a játék neve nem kerül a naplóba.
    let options = state.args[3..].join(" ");
    state.log(&format!("Moonlight kapcsolók: {options}"));
    STATE.with(|cell| *cell.borrow_mut() = Some(state));
    HOME_VK.store(home, Ordering::Relaxed);

    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let class = wide("MoonlightHomeProba");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Home").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            eprintln!(
                "Nem nyílt meg az ablak: {}",
                std::io::Error::last_os_error()
            );
            return 1;
        }
        WINDOW.store(hwnd as isize, Ordering::Relaxed);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(catch_home), instance, 0);
        if hook.is_null() {
            eprintln!(
                "Nem sikerült figyelni a Home gombot: {}",
                std::io::Error::last_os_error()
            );
            return 1;
        }
        SetTimer(hwnd, TIMER_ID, 50, None);
        bring_to_front(hwnd);
        message_loop();
        UnhookWindowsHookEx(hook);
    }

    with_state(|s| {
        let summary = format!(
            "ÖSSZESÍTÉS: indítás {}, visszatérés Home gombbal {}, ebből előtérben {}, \
             kényszerített leállítás {}, leglassabb leállás {} ms",
            s.starts,
            s.returns,
            s.focused,
            s.killed,
            s.slowest.as_millis()
        );
        s.log(&summary);
    });
    0
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            WM_HOME => on_home(hwnd),
            WM_TIMER => on_timer(hwnd),
            WM_KEYDOWN => {
                let first_press = lparam & (1 << 30) == 0;
                if first_press && wparam == usize::from(VK_RETURN) {
                    start(hwnd);
                } else if first_press && wparam == usize::from(VK_ESCAPE) {
                    // Futó stream mellett nem lépünk ki, mert akkor nincs, ami elkapja a Home gombot.
                    if with_state(|s| s.running.is_none()).unwrap_or(false) {
                        DestroyWindow(hwnd);
                    }
                }
            }
            WM_PAINT => paint(hwnd),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        0
    }
}

fn set_status(hwnd: HWND, text: String) {
    with_state(|s| s.status = text);
    unsafe { InvalidateRect(hwnd, null(), 1) };
}

fn start(hwnd: HWND) {
    let result = with_state(|s| {
        if s.running.is_some() {
            return None;
        }
        s.starts += 1;
        let number = s.starts;
        s.log(&format!("{number}. indítás"));
        let output =
            File::create("moonlight-naplo.txt").map_or_else(|_| Stdio::null(), Stdio::from);
        let spawned = Command::new(&s.exe)
            .args(&s.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(output)
            .spawn();
        Some(match spawned {
            Ok(child) => {
                let pid = child.id();
                s.running = Some(Running {
                    child,
                    started: Instant::now(),
                    windows: Vec::new(),
                    home_at: None,
                    close_sent: None,
                    killed: false,
                });
                Ok(pid)
            }
            Err(error) => Err(error.to_string()),
        })
    });
    match result.flatten() {
        Some(Ok(pid)) => {
            unsafe { AllowSetForegroundWindow(pid) };
            set_status(hwnd, "Starting...".into());
        }
        Some(Err(error)) => {
            log(&format!("HIBA: a Moonlight nem indult el: {error}"));
            set_status(hwnd, "Moonlight failed to start".into());
        }
        None => {}
    }
}

fn on_home(hwnd: HWND) {
    let running = with_state(|s| s.running.as_ref().map(|r| r.home_at.is_some())).flatten();
    log(match running {
        Some(false) => "Home gomb elkapva, fut a Moonlight",
        Some(true) => "Home gomb újra, a leállás már folyamatban van",
        None => "Home gomb elkapva, nem fut a Moonlight",
    });
    if running == Some(false) {
        with_state(|s| {
            if let Some(r) = &mut s.running {
                r.home_at = Some(Instant::now());
            }
        });
        set_status(hwnd, "Closing stream...".into());
    }
    // Előbb a kezdőlap jön elő, a stream a háttérben áll le.
    let how = bring_to_front(hwnd);
    log(&format!("Kezdőlap előtérbe hozása: {how}"));
    if running == Some(false) {
        ask_to_close();
    }
}

/// WM_CLOSE a Moonlight látható ablakainak. Ez ugyanaz, mint az ablak bezárása.
fn ask_to_close() {
    let Some(pid) = with_state(|s| s.running.as_ref().map(|r| r.child.id())).flatten() else {
        return;
    };
    let windows = visible_windows(pid);
    for window in &windows {
        unsafe { PostMessageW(window.hwnd as HWND, WM_CLOSE, 0, 0) };
    }
    with_state(|s| {
        s.log(&format!(
            "Leállítás kérve, ablakok száma: {}",
            windows.len()
        ));
        if let Some(r) = &mut s.running {
            r.close_sent = Some(Instant::now());
        }
    });
}

enum Tick {
    Idle,
    AskAgain,
    Exited { by_home: bool, status: String },
}

fn on_timer(hwnd: HWND) {
    let Some(pid) = with_state(|s| s.running.as_ref().map(|r| r.child.id())).flatten() else {
        return;
    };
    let current: Vec<String> = visible_windows(pid).into_iter().map(|w| w.class).collect();

    let tick = with_state(|s| {
        let Some(mut r) = s.running.take() else {
            return Tick::Idle;
        };

        if let Ok(Some(code)) = r.child.try_wait() {
            let by_home = r.home_at.is_some();
            if let Some(at) = r.home_at {
                let took = at.elapsed();
                s.returns += 1;
                s.slowest = s.slowest.max(took);
                s.log(&format!(
                    "A Moonlight leállt, {} ms a Home gomb után, {code}",
                    took.as_millis()
                ));
            } else {
                s.log(&format!("A Moonlight Home gomb nélkül állt le, {code}"));
            }
            return Tick::Exited {
                by_home,
                status: "OK: start    Esc: exit".into(),
            };
        }

        if current != r.windows {
            let ms = r.started.elapsed().as_millis();
            // A stream ablaka SDL_app osztályú. A többi a Moonlight saját felülete.
            s.log(&format!(
                "Moonlight ablakok {ms} ms után: [{}]",
                current.join(", ")
            ));
            r.windows = current;
        }

        let mut tick = Tick::Idle;
        if let Some(at) = r.home_at {
            if at.elapsed() > CLOSE_LIMIT && !r.killed {
                r.killed = true;
                s.killed += 1;
                s.log("FIGYELEM: a Moonlight 10 mp alatt nem állt le, kényszerített leállítás");
                if let Err(error) = r.child.kill() {
                    s.log(&format!("HIBA: a leállítás nem sikerült: {error}"));
                }
            } else if !r.killed && r.close_sent.is_none_or(|sent| sent.elapsed() > CLOSE_RETRY) {
                r.close_sent = Some(Instant::now());
                tick = Tick::AskAgain;
            }
        }
        s.running = Some(r);
        tick
    });

    match tick {
        Some(Tick::AskAgain) => ask_to_close(),
        Some(Tick::Exited { by_home, status }) => {
            set_status(hwnd, status);
            let how = bring_to_front(hwnd);
            let front = is_front(hwnd);
            log(&format!("Kezdőlap a leállás után: {how}"));
            if by_home && front {
                with_state(|s| s.focused += 1);
            }
        }
        _ => {}
    }
}

fn is_front(hwnd: HWND) -> bool {
    unsafe { GetForegroundWindow() == hwnd }
}

/// Előtérbe hozza az ablakot. A visszaadott szöveg megmondja, melyik módszer vált be.
fn bring_to_front(hwnd: HWND) -> &'static str {
    unsafe {
        if is_front(hwnd) {
            return "OK, már elöl volt";
        }
        SetForegroundWindow(hwnd);
        if is_front(hwnd) {
            return "OK, elsőre";
        }
        // A Windows tilthatja az előtérbe lépést. Az elöl lévő ablak
        // beviteli sorához csatlakozva ez engedélyezett.
        let own = GetCurrentThreadId();
        let front = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        if front != 0 && front != own && AttachThreadInput(own, front, 1) != 0 {
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            AttachThreadInput(own, front, 0);
        }
        if is_front(hwnd) {
            "OK, második módszerrel"
        } else {
            "NEM SIKERÜLT"
        }
    }
}

struct Window {
    hwnd: isize,
    class: String,
}

struct Search {
    pid: u32,
    found: Vec<Window>,
}

fn visible_windows(pid: u32) -> Vec<Window> {
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> i32 {
        unsafe {
            let search = &mut *(lparam as *mut Search);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == search.pid && IsWindowVisible(hwnd) != 0 {
                let mut name = [0u16; 128];
                let len = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32).max(0);
                let class = String::from_utf16_lossy(&name[..len as usize]);
                search.found.push(Window {
                    hwnd: hwnd as isize,
                    class,
                });
            }
        }
        1
    }
    let mut search = Search {
        pid,
        found: Vec::new(),
    };
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
    search.found
}

fn paint(hwnd: HWND) {
    let status = with_state(|s| s.status.clone()).unwrap_or_default();
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut area: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut area);
        let height = area.bottom;

        let background = CreateSolidBrush(0x0020_1814);
        FillRect(dc, &area, background);
        DeleteObject(background);

        // Egyetlen csempe van, és mindig ki van jelölve.
        let tile = RECT {
            left: area.right / 2 - height / 4,
            right: area.right / 2 + height / 4,
            top: height * 3 / 10,
            bottom: height * 6 / 10,
        };
        let border = height / 100;
        let outer = RECT {
            left: tile.left - border,
            top: tile.top - border,
            right: tile.right + border,
            bottom: tile.bottom + border,
        };
        let white = CreateSolidBrush(0x00FF_FFFF);
        FillRect(dc, &outer, white);
        DeleteObject(white);
        let fill = CreateSolidBrush(0x0080_5030);
        FillRect(dc, &tile, fill);
        DeleteObject(fill);

        SetBkMode(dc, TRANSPARENT as _);
        SetTextColor(dc, 0x00FF_FFFF);
        draw_text(dc, "Moonlight", tile, height / 18);
        let below = RECT {
            left: 0,
            right: area.right,
            top: height * 7 / 10,
            bottom: height * 8 / 10,
        };
        draw_text(dc, &status, below, height / 30);
        EndPaint(hwnd, &ps);
    }
}

unsafe fn draw_text(dc: HDC, text: &str, mut area: RECT, size: i32) {
    unsafe {
        let mut font: LOGFONTW = std::mem::zeroed();
        font.lfHeight = -size;
        for (slot, unit) in font.lfFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
            *slot = unit;
        }
        let handle = CreateFontIndirectW(&font);
        let old = SelectObject(dc, handle);
        let text = wide(text);
        DrawTextW(
            dc,
            text.as_ptr(),
            -1,
            &mut area,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        SelectObject(dc, old);
        DeleteObject(handle);
    }
}
