# Cửa sổ cài đặt AI Worker

Cửa sổ của bộ cài [AI Worker](https://github.com/anhle9x/ai-worker), một chương trình cho macOS, Windows và Ubuntu.
English: [README.md](README.md).

Đây là một lớp vỏ mỏng làm bằng [Tauri](https://tauri.app): nó hiện các trang của thư mục `ui` đi kèm, chạy chương trình cài, đọc
các dòng `@@` chương trình đó in ra và gửi trạng thái cho trang. Các trang, chữ (tiếng Anh và tiếng Việt) và phần cài nằm trong repo
AI Worker, nên đổi chữ hay đổi trang không cần vỏ mới. Vỏ không bao giờ hỏi mật khẩu: phần cài hỏi qua hệ điều hành (osascript,
pkexec, UAC).

| Đường dẫn | Là gì |
| --- | --- |
| `crates/aiw-steps` | Đọc các dòng `@@` thành trạng thái của màn Cài đặt và Xong. Chỉ dùng thư viện chuẩn. |
| `cases/` | Các ca `@@` dùng chung, chép từ `tests/setup-window/cases` trong repo AI Worker. Giữ hai bên giống nhau. |
| `shell/` | Cửa sổ. |

## Nó tìm ở đâu

| Cái gì | Ở đâu |
| --- | --- |
| Các trang | `AIW_SETUP_UI`, không thì `ui/` trong `Contents/Resources` (macOS) hoặc cạnh chương trình |
| Chương trình cài | `AIW_SETUP_PROGRAM`, không thì `setup/install-steps.sh` (macOS, Linux) hoặc `setup\INSTALL-Windows.bat` (Windows) ở cùng chỗ |
| Ngôn ngữ | `AI_WORKER_LANG`, không thì `LANG` |

Trang gọi `install(args)` và nghe sự kiện `run`: các bước, nhật ký, ghi chú, lệnh cần dán, kết quả.

## Dựng và kiểm

```bash
cargo test -p aiw-steps
```

```bash
cargo build --release -p ai-worker-setup
```

Linux cần `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev`. CI dựng macOS universal, Windows x64, Linux amd64 và Linux arm64;
tag `v*` tạo bản phát hành kèm `SHA256SUMS`, repo AI Worker ghim theo đó.
