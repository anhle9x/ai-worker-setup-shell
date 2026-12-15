// The window of the AI Worker setup. A thin shell: it shows the pages of a ui folder that ships next to it (so a change of
// words or pages needs no new shell), runs the install program the installer ships, reads its lines with aiw-steps and sends
// the state to the page. It never asks for a password: install-steps.sh asks through the system (osascript, pkexec, UAC).
// Cửa sổ cài đặt AI Worker. Một lớp vỏ mỏng: hiện các trang của thư mục ui đi kèm (nên đổi chữ hay đổi trang không cần vỏ
// mới), chạy chương trình cài đi kèm bộ cài, đọc các dòng của nó bằng aiw-steps và gửi trạng thái cho trang. Vỏ không bao
// giờ hỏi mật khẩu: install-steps.sh hỏi qua hệ điều hành (osascript, pkexec, UAC).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aiw_steps::{Outcome, StepRun};
use serde::Serialize;
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
use tauri::{App, AppHandle, Assets, Emitter, Manager, Runtime, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// The folder of this program's files: Contents/Resources on a Mac, the program's own folder elsewhere.
/// Thư mục chứa các file đi kèm: Contents/Resources trên Mac, chính thư mục của chương trình ở nơi khác.
fn resources() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    if cfg!(target_os = "macos") {
        dir.join("../Resources")
    } else {
        dir
    }
}

/// The ui folder: AIW_SETUP_UI when set (to try pages without building), else "ui" in the resources.
/// Thư mục ui: AIW_SETUP_UI nếu có (để thử trang mà không dựng), không thì "ui" trong thư mục đi kèm.
fn ui_dir() -> PathBuf {
    std::env::var_os("AIW_SETUP_UI").map(PathBuf::from).unwrap_or_else(|| resources().join("ui"))
}

/// The folder of the install scripts: AIW_SETUP_DIR when set, else "setup" in the resources.
/// Thư mục các script cài: AIW_SETUP_DIR nếu có, không thì "setup" trong thư mục đi kèm.
fn setup_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("AIW_SETUP_DIR") {
        return PathBuf::from(d);
    }
    // on Windows the program itself sits in the setup folder, next to install-steps.ps1
    // trên Windows chính chương trình nằm trong thư mục setup, cạnh install-steps.ps1
    let res = resources();
    if res.join("setup").is_dir() {
        res.join("setup")
    } else {
        res
    }
}

/// No console window for a program started from here (Windows); nothing elsewhere.
/// Không mở cửa sổ dòng lệnh cho chương trình chạy từ đây (Windows); nơi khác không làm gì.
fn no_console(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// The pages, read from the ui folder at run time; the page built into the program says the folder is missing.
/// Các trang, đọc từ thư mục ui lúc chạy; trang dựng sẵn trong chương trình báo khi thiếu thư mục đó.
struct UiFolder<R: Runtime> {
    dir: PathBuf,
    built_in: Box<dyn Assets<R>>,
}

impl<R: Runtime> UiFolder<R> {
    fn file(&self, key: &AssetKey) -> Option<Vec<u8>> {
        let rel = Path::new(key.as_ref().trim_start_matches('/'));
        // only plain names inside the folder: no "..", no root, no drive
        // chỉ tên thường bên trong thư mục: không "..", không gốc, không ổ đĩa
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            return None;
        }
        std::fs::read(self.dir.join(rel)).ok()
    }
}

impl<R: Runtime> Assets<R> for UiFolder<R> {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        match self.file(key) {
            Some(bytes) => Some(Cow::Owned(bytes)),
            None if self.dir.join("index.html").is_file() => None,
            None => self.built_in.get(key),
        }
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        self.built_in.iter()
    }

    fn csp_hashes(&self, html_path: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        self.built_in.csp_hashes(html_path)
    }

    fn setup(&self, app: &App<R>) {
        self.built_in.setup(app)
    }
}

/// What the page sees of the install: aiw-steps' state, with words for the states.
/// Những gì trang thấy về phần cài: trạng thái của aiw-steps, các trạng thái bằng chữ.
#[derive(Serialize, Clone)]
struct RunView {
    steps: Vec<(String, &'static str)>,
    log: String,
    notes: Vec<String>,
    manual: Vec<String>,
    outcome: Option<&'static str>,
    codex: String,
    gemini: String,
    page: String,
    locate: String,
    skills: u64,
    board: String,
    chrome: bool,
    running: bool,
}

impl RunView {
    fn of(r: &StepRun, running: bool) -> Self {
        RunView {
            steps: r.steps.iter().map(|s| (s.id.clone(), s.state.word())).collect(),
            log: r.log.clone(),
            notes: r.notes.clone(),
            manual: r.manual.clone(),
            outcome: r.outcome.map(Outcome::word),
            codex: r.codex_command.clone(),
            gemini: r.gemini_command.clone(),
            page: r.office_page.clone(),
            locate: r.locate_path.clone(),
            skills: r.skills,
            board: r.board_names.clone(),
            chrome: r.chrome_missing,
            running,
        }
    }
}

/// One command of the install program, with the page's answers as environment: setup/install-steps.sh <command> (Mac, Linux),
/// setup\INSTALL-Windows.bat <command> (Windows). AIW_SETUP_PROGRAM replaces the program (tests).
/// Một lệnh của chương trình cài, các câu trả lời của trang là biến môi trường: setup/install-steps.sh <lệnh> (Mac, Linux),
/// setup\INSTALL-Windows.bat <lệnh> (Windows). AIW_SETUP_PROGRAM thay chương trình đó (bài kiểm).
fn install_program(command: &str, env: &HashMap<String, String>) -> Command {
    let setup = setup_dir();
    let mut c = if let Some(p) = std::env::var_os("AIW_SETUP_PROGRAM") {
        Command::new(p)
    } else if cfg!(windows) {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(setup.join("install-steps.ps1"));
        c
    } else {
        let mut c = Command::new("/bin/bash");
        c.arg(setup.join("install-steps.sh"));
        c
    };
    no_console(&mut c);
    c.arg(command).envs(env).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if setup.is_dir() {
        c.current_dir(&setup);
    }
    c
}

/// Every line of one stream, to `each`, until the stream ends.
/// Mọi dòng của một luồng, đưa cho `each`, tới khi luồng hết.
fn lines(stream: impl Read + Send + 'static, each: impl Fn(String) + Send + 'static) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            if buf.last() == Some(&b'\n') {
                buf.pop();
            }
            // Windows programs end their lines with \r\n: the \r is not part of the line
            // chương trình Windows kết thúc dòng bằng \r\n: \r không thuộc về dòng
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            each(String::from_utf8_lossy(&buf).into_owned());
            buf.clear();
        }
    })
}

/// Runs a command and its two streams; `each` gets every line, `end` the exit code once both streams are over.
/// Chạy một lệnh cùng hai luồng của nó; `each` nhận mọi dòng, `end` nhận mã thoát khi cả hai luồng đã hết.
fn run_lines(
    mut cmd: Command,
    each: impl Fn(String) + Send + Sync + 'static,
    end: impl FnOnce(i32) + Send + 'static,
) -> Result<(), String> {
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let each = Arc::new(each);
    let e1 = each.clone();
    let out = lines(child.stdout.take().unwrap(), move |l| e1(l));
    let e2 = each.clone();
    let err = lines(child.stderr.take().unwrap(), move |l| e2(l));
    std::thread::spawn(move || {
        let status = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
        let _ = out.join();
        let _ = err.join();
        end(status);
    });
    Ok(())
}

#[derive(Serialize, Clone)]
struct JobLine {
    job: String,
    line: String,
}

#[derive(Serialize, Clone)]
struct JobEnd {
    job: String,
    status: i32,
}

/// The install: "install" of the install program, its lines read with aiw-steps; the state comes back as "run" events, the
/// last one with running false.
/// Việc cài: lệnh "install" của chương trình cài, các dòng đọc bằng aiw-steps; trạng thái gửi lại qua sự kiện "run", sự kiện
/// cuối có running là false.
#[tauri::command]
fn install(app: AppHandle, env: HashMap<String, String>) -> Result<(), String> {
    let run = Arc::new(Mutex::new(StepRun::new()));
    let (r1, a1) = (run.clone(), app.clone());
    run_lines(
        install_program("install", &env),
        move |line| {
            let view = {
                let mut r = r1.lock().unwrap();
                r.take(&line);
                RunView::of(&r, true)
            };
            let _ = a1.emit("run", view);
        },
        move |status| {
            let view = {
                let mut r = run.lock().unwrap();
                r.end(status);
                RunView::of(&r, false)
            };
            let _ = app.emit("run", view);
        },
    )
}

/// Any other command of the install program (probe, desktop, codex, cursor): its plain lines come back as "job-line"
/// events and its exit code as "job-end", both with the page's name for the job.
/// Các lệnh khác của chương trình cài (probe, desktop, codex, cursor): các dòng gửi lại qua sự kiện "job-line" và mã thoát
/// qua "job-end", cả hai kèm tên việc do trang đặt.
#[tauri::command]
fn steps(app: AppHandle, job: String, command: String, env: HashMap<String, String>) -> Result<(), String> {
    let (a1, j1) = (app.clone(), job.clone());
    run_lines(
        install_program(&command, &env),
        move |line| {
            let _ = a1.emit("job-line", JobLine { job: j1.clone(), line });
        },
        move |status| {
            let _ = app.emit("job-end", JobEnd { job, status });
        },
    )
}

/// A program the install found (claude auth login, codex login): no input, no output kept; its exit code comes back as
/// "job-end". It must be an absolute path to a file.
/// Một chương trình phần cài đã tìm thấy (claude auth login, codex login): không nhập, không giữ đầu ra; mã thoát gửi lại qua
/// "job-end". Nó phải là đường dẫn tuyệt đối tới một file.
#[tauri::command]
fn exec(app: AppHandle, job: String, program: String, args: Vec<String>) -> Result<(), String> {
    if !Path::new(&program).is_absolute() || !Path::new(&program).is_file() {
        return Err(format!("not a program: {program}"));
    }
    let mut child = no_console(&mut Command::new(&program))
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let status = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
        let _ = app.emit("job-end", JobEnd { job, status });
    });
    Ok(())
}

/// Opens a web page (https), a settings page (x-apple.systempreferences), a file, or an app by name (Mac).
/// Mở một trang web (https), một trang cài đặt (x-apple.systempreferences), một file, hoặc một app theo tên (Mac).
#[tauri::command]
fn open(target: String, app: Option<String>) -> Result<(), String> {
    let ok = target.starts_with("https://")
        || target.starts_with("x-apple.systempreferences:")
        || target.starts_with("ms-settings:")
        || Path::new(&target).is_absolute()
        || (target.is_empty() && app.is_some());
    if !ok {
        return Err(format!("will not open: {target}"));
    }
    let mut c = if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/bin/open");
        if let Some(a) = &app {
            c.arg("-a").arg(a);
        }
        c
    } else if cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.args(["/d", "/c", "start", ""]);
        c
    } else {
        Command::new("xdg-open")
    };
    if !target.is_empty() {
        c.arg(&target);
    }
    no_console(&mut c);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Runs the location app once as the plugin does (open -W -n <app> --args <file>), so macOS shows its Allow box, and returns
/// what it wrote: read again every second for up to 35 seconds, since open -W sometimes returns at once.
/// Chạy app định vị một lần như plugin chạy (open -W -n <app> --args <file>), để macOS hiện hộp Allow, rồi trả về những gì app
/// ghi: đọc lại mỗi giây, tối đa 35 giây, vì open -W có lúc trả về ngay.
#[tauri::command]
async fn locate(app_path: String) -> Result<String, String> {
    if !cfg!(target_os = "macos") || !Path::new(&app_path).is_absolute() {
        return Err("location is only asked on a Mac".into());
    }
    let file = std::env::temp_dir().join(format!("ai-worker-locate-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let status = Command::new("/usr/bin/open")
        .args(["-W", "-n", &app_path, "--args"])
        .arg(&file)
        .status()
        .map_err(|e| e.to_string())?;
    let _ = status;
    let mut answer = String::new();
    for _ in 0..35 {
        answer = std::fs::read_to_string(&file).unwrap_or_default();
        if !answer.trim().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let _ = std::fs::remove_file(&file);
    Ok(answer)
}

/// The name macOS shows for an app (its CFBundleName): the location app's Allow box carries it.
/// Tên macOS hiện cho một app (CFBundleName của nó): hộp Allow của app định vị mang tên này.
#[tauri::command]
fn app_name(app_path: String) -> String {
    let plist = std::fs::read_to_string(Path::new(&app_path).join("Contents/Info.plist")).unwrap_or_default();
    plist
        .split("<key>CFBundleName</key>")
        .nth(1)
        .and_then(|rest| rest.split("<string>").nth(1))
        .and_then(|s| s.split("</string>").next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "AI Worker".into())
}

/// Puts text on the clipboard.
/// Đưa chữ vào bộ nhớ tạm.
#[tauri::command]
fn copy(text: String) -> Result<(), String> {
    let mut c = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/pbcopy")
    } else if cfg!(windows) {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-Command", "Set-Clipboard -Value ([Console]::In.ReadToEnd())"]);
        c
    } else {
        let mut c = Command::new("xclip");
        c.args(["-selection", "clipboard"]);
        c
    };
    let mut child = no_console(&mut c).stdin(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    use std::io::Write;
    child.stdin.take().unwrap().write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    child.wait().map(|_| ()).map_err(|e| e.to_string())
}

/// What the page needs to start: the language (AI_WORKER_LANG, else the system's), the installer's version, the system.
/// Những gì trang cần lúc đầu: ngôn ngữ (AI_WORKER_LANG, không thì của hệ điều hành), phiên bản bộ cài, hệ điều hành.
#[derive(Serialize)]
struct Info {
    language: String,
    version: String,
    os: &'static str,
    auto: bool,
}

#[tauri::command]
fn info() -> Info {
    let lang = std::env::var("AI_WORKER_LANG")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(system_language)
        .unwrap_or_default();
    Info {
        language: if lang.starts_with("vi") { "vi".into() } else { "en".into() },
        version: version(),
        os: std::env::consts::OS,
        auto: std::env::var("AIW_SETUP_AUTO").as_deref() == Ok("1"),
    }
}

/// The system's first language: the Mac's AppleLanguages, else LANG.
/// Ngôn ngữ đầu tiên của hệ điều hành: AppleLanguages của Mac, không thì LANG.
fn system_language() -> Option<String> {
    if cfg!(target_os = "macos") {
        let out = Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLanguages"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let first = text.split('"').nth(1).map(str::to_string);
        if first.is_some() {
            return first;
        }
    }
    if cfg!(windows) {
        let out = no_console(Command::new("powershell.exe").args(["-NoProfile", "-Command", "(Get-UICulture).Name"])).output().ok()?;
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !name.is_empty() {
            return Some(name);
        }
    }
    std::env::var("LANG").ok()
}

/// For the tests that click through the window by themselves (AIW_SETUP_AUTO=1): one line added to the file AIW_SETUP_LOG.
/// Cho các bài thử tự bấm qua cửa sổ (AIW_SETUP_AUTO=1): thêm một dòng vào file AIW_SETUP_LOG.
#[tauri::command]
fn log(line: String) {
    let Some(file) = std::env::var_os("AIW_SETUP_LOG") else { return };
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{line}");
    }
}

/// The installer's version: CFBundleShortVersionString of the app on a Mac, else a "version" file in the resources.
/// Phiên bản bộ cài: CFBundleShortVersionString của app trên Mac, không thì file "version" trong thư mục đi kèm.
fn version() -> String {
    let res = resources();
    if let Ok(plist) = std::fs::read_to_string(res.join("../Info.plist")) {
        if let Some(rest) = plist.split("<key>CFBundleShortVersionString</key>").nth(1) {
            if let Some(v) = rest.split("<string>").nth(1).and_then(|s| s.split("</string>").next()) {
                return v.trim().to_string();
            }
        }
    }
    std::fs::read_to_string(res.join("version")).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// Asks before the window closes while this is true (the install is running): the page gets "close-requested" and decides.
/// Hỏi trước khi đóng cửa sổ khi giá trị này là true (đang cài): trang nhận "close-requested" và quyết định.
static GUARD_CLOSE: AtomicBool = AtomicBool::new(false);

#[tauri::command]
fn guard_close(on: bool) {
    GUARD_CLOSE.store(on, Ordering::SeqCst);
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn set_title(app: AppHandle, title: String) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_title(&title);
    }
}

/// AIW_SETUP_WINDOW=classic runs the window this shell replaces, when it ships next to it as <this program>-classic.
/// AIW_SETUP_WINDOW=classic chạy cửa sổ cũ mà vỏ này thay, khi nó đi kèm dưới tên <chương trình này>-classic.
fn classic_window() {
    if std::env::var("AIW_SETUP_WINDOW").as_deref() != Ok("classic") {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let mut name = exe.file_stem().unwrap_or_default().to_os_string();
    name.push("-classic");
    let mut classic = exe.with_file_name(name);
    if let Some(ext) = exe.extension() {
        classic.set_extension(ext);
    }
    if classic.is_file() {
        let status = Command::new(classic).args(std::env::args_os().skip(1)).status();
        std::process::exit(status.ok().and_then(|s| s.code()).unwrap_or(1));
    }
}

fn main() {
    classic_window();
    let mut context = tauri::generate_context!();
    let built_in = context.set_assets(Box::new(EmptyAssets));
    context.set_assets(Box::new(UiFolder { dir: ui_dir(), built_in }));
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![install, steps, exec, open, locate, app_name, copy, info, guard_close, quit, set_title, log])
        .setup(|app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Install AI Worker")
                .inner_size(760.0, 560.0)
                .resizable(false)
                .maximizable(false)
                .center()
                .build()?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if GUARD_CLOSE.load(Ordering::SeqCst) {
                    api.prevent_close();
                    let _ = window.emit("close-requested", ());
                } else {
                    window.app_handle().exit(0);
                }
            }
        })
        .run(context)
        .unwrap_or_else(|e| {
            // 9: the installers run their older window instead (no WebView2, no desktop)
            // 9: bộ cài chạy cửa sổ cũ thay vào (không có WebView2, không có màn hình)
            eprintln!("the setup window could not start: {e}");
            std::process::exit(9);
        });
}

/// A stand-in while the built-in pages are taken out of the context.
/// Vật thế chỗ trong lúc lấy các trang dựng sẵn ra khỏi context.
struct EmptyAssets;

impl<R: Runtime> Assets<R> for EmptyAssets {
    fn get(&self, _: &AssetKey) -> Option<Cow<'_, [u8]>> {
        None
    }
    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(std::iter::empty())
    }
    fn csp_hashes(&self, _: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}
