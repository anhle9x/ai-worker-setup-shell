// The window of the AI Worker setup. A thin shell: it shows the pages of a ui folder that ships next to it (so a change of
// words or pages needs no new shell), runs the install program the installer names, reads its lines with aiw-steps and sends
// the state to the page. It never asks for a password: install-steps.sh asks through the system (osascript, pkexec, UAC).
// Cửa sổ cài đặt AI Worker. Một lớp vỏ mỏng: hiện các trang của thư mục ui đi kèm (nên đổi chữ hay đổi trang không cần vỏ
// mới), chạy chương trình cài mà bộ cài chỉ định, đọc các dòng của nó bằng aiw-steps và gửi trạng thái cho trang. Vỏ không
// bao giờ hỏi mật khẩu: install-steps.sh hỏi qua hệ điều hành (osascript, pkexec, UAC).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aiw_steps::{Outcome, StepRun};
use serde::Serialize;
use std::borrow::Cow;
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
use tauri::{App, AppHandle, Assets, Emitter, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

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
}

impl From<&StepRun> for RunView {
    fn from(r: &StepRun) -> Self {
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
        }
    }
}

/// The install program: AIW_SETUP_PROGRAM when set, else setup/install-steps.sh (Mac, Ubuntu) or
/// setup\INSTALL-Windows.bat (Windows) in the resources.
/// Chương trình cài: AIW_SETUP_PROGRAM nếu có, không thì setup/install-steps.sh (Mac, Ubuntu) hoặc
/// setup\INSTALL-Windows.bat (Windows) trong thư mục đi kèm.
fn install_program(args: &[String]) -> Command {
    if let Some(p) = std::env::var_os("AIW_SETUP_PROGRAM") {
        let mut c = Command::new(p);
        c.args(args);
        return c;
    }
    let setup = resources().join("setup");
    if cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.arg("/d").arg("/c").arg(setup.join("INSTALL-Windows.bat")).args(args);
        c
    } else {
        let mut c = Command::new("/bin/bash");
        c.arg(setup.join("install-steps.sh")).args(args);
        c
    }
}

/// Lines of one stream, each fed to the shared run and sent to the page.
/// Các dòng của một luồng, mỗi dòng đưa vào lượt chung và gửi cho trang.
fn pump(stream: impl Read + Send + 'static, run: Arc<Mutex<StepRun>>, app: AppHandle) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        while matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
            if buf.last() == Some(&b'\n') {
                buf.pop();
            }
            let line = String::from_utf8_lossy(&buf).into_owned();
            buf.clear();
            let view = {
                let mut r = run.lock().unwrap();
                r.take(&line);
                RunView::from(&*r)
            };
            let _ = app.emit("run", view);
        }
    })
}

/// Starts the install with the page's answers as arguments; the state comes back as "run" events, the last one with an outcome.
/// Bắt đầu cài, các câu trả lời của trang là tham số; trạng thái gửi lại qua sự kiện "run", sự kiện cuối có kết quả.
#[tauri::command]
fn install(app: AppHandle, args: Vec<String>) -> Result<(), String> {
    let mut child = install_program(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let run = Arc::new(Mutex::new(StepRun::new()));
    let out = pump(child.stdout.take().unwrap(), run.clone(), app.clone());
    let err = pump(child.stderr.take().unwrap(), run.clone(), app.clone());
    std::thread::spawn(move || {
        let status = child.wait().ok().and_then(|s| s.code()).unwrap_or(1);
        let _ = out.join();
        let _ = err.join();
        let view = {
            let mut r = run.lock().unwrap();
            r.end(status);
            RunView::from(&*r)
        };
        let _ = app.emit("run", view);
    });
    Ok(())
}

/// The language the page starts in: AI_WORKER_LANG, else the system's.
/// Ngôn ngữ trang mở đầu: AI_WORKER_LANG, không thì của hệ điều hành.
#[tauri::command]
fn language() -> String {
    let lang = std::env::var("AI_WORKER_LANG").or_else(|_| std::env::var("LANG")).unwrap_or_default();
    if lang.starts_with("vi") { "vi".into() } else { "en".into() }
}

fn main() {
    let mut context = tauri::generate_context!();
    let built_in = context.set_assets(Box::new(EmptyAssets));
    context.set_assets(Box::new(UiFolder { dir: ui_dir(), built_in }));
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![install, language])
        .setup(|app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Install AI Worker")
                .inner_size(760.0, 560.0)
                .resizable(false)
                .build()?;
            let _ = app.get_webview_window("main");
            Ok(())
        })
        .run(context)
        .expect("the setup window could not start");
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
