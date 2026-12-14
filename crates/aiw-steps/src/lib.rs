//! The @@ lines the AI Worker install prints (install-steps.sh, INSTALL-Windows.bat), read into the state of the
//! Installation and Done screens. Standard library only, no window, so `cargo test` runs it on a machine with no screen.
//! The rules are docs/SETUP-WINDOW.md in the AI Worker repository; the same cases (../../cases) check every reader.
//! Các dòng @@ mà phần cài AI Worker in ra (install-steps.sh, INSTALL-Windows.bat), đọc thành trạng thái của màn Cài đặt
//! và Xong. Chỉ dùng thư viện chuẩn, không có cửa sổ, nên `cargo test` chạy được trên máy không màn hình.
//! Quy tắc là docs/SETUP-WINDOW.vi.md trong repo AI Worker; cùng các ca (../../cases) kiểm mọi bộ đọc.

/// Where one step stands.
/// Một bước đang ở đâu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Waiting,
    Running,
    Done,
    Failed,
}

impl StepState {
    /// The word the cases and the screen use.
    /// Chữ mà các ca và màn hình dùng.
    pub fn word(self) -> &'static str {
        match self {
            StepState::Waiting => "waiting",
            StepState::Running => "running",
            StepState::Done => "done",
            StepState::Failed => "failed",
        }
    }
}

/// How the install ended.
/// Phần cài kết thúc ra sao.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Manual,
    Failed,
}

impl Outcome {
    /// The word the cases and the screen use.
    /// Chữ mà các ca và màn hình dùng.
    pub fn word(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Manual => "manual",
            Outcome::Failed => "failed",
        }
    }
}

/// One step of the list.
/// Một bước trong danh sách.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub id: String,
    pub state: StepState,
}

/// What the install has said so far.
/// Những gì phần cài đã báo tới giờ.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepRun {
    pub steps: Vec<Step>,
    pub log: String,
    pub notes: Vec<String>,
    pub manual: Vec<String>,
    pub outcome: Option<Outcome>,
    pub codex_command: String,
    pub gemini_command: String,
    pub office_page: String,
    pub locate_path: String,
    pub skills: u64,
    pub board_names: String,
    /// Google Chrome is not on the computer (the @@chrome line of install-deps.sh)
    /// Máy chưa có Google Chrome (dòng @@chrome của install-deps.sh)
    pub chrome_missing: bool,
}

impl StepRun {
    /// An empty run, before the install starts.
    /// Một lượt trống, trước khi phần cài bắt đầu.
    pub fn new() -> Self {
        Self::default()
    }

    /// One line: an @@ line changes the screen, anything else goes to the log.
    /// Một dòng: dòng @@ đổi màn hình, các dòng khác vào nhật ký.
    pub fn take(&mut self, raw: &str) {
        let mut line: String = raw.chars().filter(|&c| c != '\0' && c != '\u{FEFF}').collect();
        while line.ends_with('\r') {
            line.pop();
        }
        let Some(rest) = line.strip_prefix("@@") else {
            self.log.push_str(&line);
            self.log.push('\n');
            return;
        };
        let (key, value) = match rest.find(' ') {
            Some(i) => (&rest[..i], rest[i + 1..].trim_matches(|c: char| c == ' ' || c == '\t')),
            None => (rest, ""),
        };
        match key {
            "steps" => {
                self.steps = value
                    .split([' ', '\t'])
                    .filter(|s| !s.is_empty())
                    .map(|s| Step { id: s.to_string(), state: StepState::Waiting })
                    .collect();
            }
            "step" => {
                for s in self.steps.iter_mut().filter(|s| s.state == StepState::Running) {
                    s.state = StepState::Done;
                }
                if let Some(s) = self.steps.iter_mut().find(|s| s.id == value) {
                    s.state = StepState::Running;
                } else {
                    // a step the list did not announce: it goes before the steps still waiting, so the order stays the real one
                    // bước danh sách chưa báo trước: đặt trước các bước còn chờ, để thứ tự đúng như khi chạy
                    let at = self.steps.iter().position(|s| s.state == StepState::Waiting).unwrap_or(self.steps.len());
                    self.steps.insert(at, Step { id: value.to_string(), state: StepState::Running });
                }
            }
            "manual" if !value.is_empty() => self.manual.push(value.to_string()),
            "note" if !value.is_empty() => self.notes.push(value.to_string()),
            "manual" | "note" => {}
            "codex-login" => self.codex_command = value.to_string(),
            "gemini-login" => self.gemini_command = value.to_string(),
            "page" => self.office_page = value.to_string(),
            "locate" => self.locate_path = value.to_string(),
            "skills" => {
                self.skills = if value.bytes().all(|b| b.is_ascii_digit()) { value.parse().unwrap_or(0) } else { 0 };
            }
            "board" => self.board_names = value.to_string(),
            "chrome" => self.chrome_missing = true,
            "done" => self.close(value),
            _ => {
                self.log.push_str(&line);
                self.log.push('\n');
            }
        }
    }

    /// The install has ended: the first ending counts. The step running is done (failed when it failed); the steps that
    /// never ran leave the list, unless it failed.
    /// Phần cài đã xong: lần kết thúc đầu tiên mới tính. Bước đang chạy là xong (lỗi nếu cài lỗi); các bước không chạy tới
    /// bị bỏ khỏi danh sách, trừ khi cài lỗi.
    pub fn close(&mut self, how: &str) {
        if self.outcome.is_some() {
            return;
        }
        let end = match how {
            "ok" => Outcome::Ok,
            "manual" => Outcome::Manual,
            _ => Outcome::Failed,
        };
        self.outcome = Some(end);
        for s in self.steps.iter_mut().filter(|s| s.state == StepState::Running) {
            s.state = if end == Outcome::Failed { StepState::Failed } else { StepState::Done };
        }
        if end != Outcome::Failed {
            self.steps.retain(|s| s.state != StepState::Waiting);
        }
    }

    /// The install program has stopped. Without an @@done line the install did not succeed, whatever its exit code.
    /// Chương trình cài đã dừng. Không có dòng @@done thì việc cài chưa thành, dù mã thoát là gì.
    pub fn end(&mut self, status: i32) {
        for s in self.steps.iter_mut().filter(|s| s.state == StepState::Running) {
            s.state = if status == 0 { StepState::Done } else { StepState::Waiting };
        }
        if self.outcome.is_none() {
            self.outcome = Some(Outcome::Failed);
        }
    }
}
