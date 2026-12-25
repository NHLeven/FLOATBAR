# FloatDock v0.3.2 — Thanh Taskbar Bồng Bềnh Chuẩn macOS Cho Windows

**FloatDock** là ứng dụng desktop nhẹ viết hoàn toàn bằng **Rust + Win32 Native API**, tái tạo thanh Dock kính mờ nổi chuẩn macOS trên Windows 10/11 với tiêu chí: **khởi chạy nền từ lúc mở máy, RAM siêu thấp (~4–9 MB), 0% CPU khi nghỉ, hiển thị gọn trên 1 màn hình khi dùng đa màn hình, tùy chỉnh độ trong suốt nền 0%–100%, đầy đủ Start / Wi-Fi / Bluetooth / Thời tiết / Đồng hồ, xem trước cửa sổ trực tiếp khi giữ chuột và hỗ trợ thay thế hoàn toàn Taskbar gốc của Windows**.

![FloatDock Dark Theme Preview](preview_dark.png)
![FloatDock Light Theme Preview](preview_light.png)

---

## 1. Tính năng nổi bật (v0.3.2)

1. **Sửa triệt để lỗi mất icon ứng dụng Xbox / UWP / MSIXVC khi thu nhỏ hoặc ẩn app xuống nền (Mới ở v0.3.2)**:
   - **Giữ nguyên icon trên Dock khi thu nhỏ (`—`) cửa sổ UWP/Xbox bị DWM Cloak**: Xử lý đúng cơ chế `DWMWA_CLOAKED` + `IsIconic` và `SHGetPropertyStoreForWindow` (`PKEY_AppUserModel_ID`) + sự kiện `EVENT_OBJECT_CLOAKED`/`UNCLOAKED`, đảm bảo khi bấm thu nhỏ (`—`) các app Xbox, Store, Settings, Photos... icon không bao giờ biến mất khỏi Dock và nhấp vào là khôi phục ngay.
   - **Trích xuất logo chính thức từ `FOLDERID_AppsFolder` & lưu cache bền vững**: Dùng `SHCreateItemInKnownFolder(FOLDERID_AppsFolder)` ưu tiên `SIIGBF_BIGGERSIZEOK` (kích hoạt `IThumbnailProvider` MRT của gói MSIX cho `XboxPcApp.exe` / `C:\XboxGames\...`), hỗ trợ đọc `AppxManifest.xml` đa dòng + `MicrosoftGame.config` và lưu đệm icon thật vào `%APPDATA%\FloatDock\icons\` để khi ẩn/đóng Xbox xuống khay hệ thống icon Xbox vẫn luôn hiển thị sắc nét.
2. **Nền Dock trong suốt tùy chỉnh được độ trong 0%–100%**:
   - Chuột phải lên Dock hoặc khay hệ thống → **`Độ trong suốt nền Dock (...)`** để chọn nhanh từ **`0%` (Trong suốt hoàn toàn — chỉ nổi Icon trên màn hình)**, `20%`, `40%`, `60%`, `75%` (chuẩn kính mờ macOS), `90%`, `100%` (đặc hoàn toàn), hoặc tăng/giảm từng bước `±10%` (và tùy chỉnh số bất kỳ `0..=100` qua `background_opacity` trong `config.json`).
   - Ở mức `0%` nền trong suốt tuyệt đối, FloatDock vẫn duy trì lớp hit-test vô hình (`alpha = 1/255`) bên trong vùng Dock giúp hiệu ứng phóng đại icon khi lướt chuột và menu chuột phải không bị đứt quãng ở khe hở giữa các icon.
3. **Sửa triệt để ghim & khởi chạy ứng dụng Microsoft Store / Spotify / Xbox / Squirrel**:
   - **Khởi chạy chuẩn Store/MSIX, Xbox, Spotify & Squirrel**: Tự phát hiện `AUMID` và tự nâng cấp đường dẫn `C:\Program Files\WindowsApps\...` hoặc `C:\XboxGames\...` sang `shell:AppsFolder\<AUMID>`, đánh thức mượt các app ẩn dưới khay hệ thống, bổ sung thư mục làm việc (`lpDirectory`), tự dò bản cập nhật `app-*` của Squirrel (Discord/Slack) và chống nảy thu nhỏ khi double-click.
4. **Xem trước trực tiếp cửa sổ/tab khi giữ chuột lâu & Cố định vị trí icon**:
   - Giữ chuột trên bất kỳ biểu tượng ứng dụng đang mở nào (~`420ms`) sẽ hiện popup thẻ kính **DWM GPU Live Thumbnails** xem trước trực tiếp các cửa sổ và hỗ trợ đóng nhanh từng cửa sổ bằng nút `×`.
   - Đồng bộ khóa chuẩn `canonical_app_key` + `AUMID` giữ cố định tuyệt đối vị trí icon trên Dock và thứ tự thẻ xem trước khi chuyển đổi tab/cửa sổ.
5. **Thay thế Taskbar gốc tràn 100% full màn hình + Tác vụ nhanh Start / Wi-Fi / Bluetooth / Thời tiết / Đồng hồ / Thùng rác**:
   - Thu hồi toàn bộ `WorkArea` trên mọi màn hình khi ẩn Taskbar gốc để cửa sổ full màn hình không còn dải trống bên dưới; khóa chặt Dock trên **1 màn hình duy nhất** khi dùng đa màn hình; cài cố định vào `%LOCALAPPDATA%\FloatDock\floatdock.exe` bằng `--install`.

---

## 2. Phân tích lựa chọn ngôn ngữ tối ưu

| Tiêu chí | **Rust + Win32 Native (Lựa chọn)** | C++ / Win32 | C# / WPF / WinUI 3 | Go + Win32 | Tauri / Electron / Python |
|---|---|---|---|---|---|
| **RAM khi chạy nền** | **~4 – 9 MB** (tự cắt working set khi nghỉ) | ~4 – 9 MB | ~45 – 120 MB (.NET CLR) | ~12 – 25 MB (GC heap) | ~100 – 350 MB (WebView2 / Chromium / VM) |
| **CPU khi không di chuột** | **0.0%** (event-driven, tắt timer khi đứng yên) | 0.0% | ~0.1 – 0.5% | ~0.1% (GC background) | ~0.5 – 2.0% |
| **Kích thước file `.exe`** | **~743 KB** (1 file duy nhất, không cần cài runtime) | ~350 KB (có thể cần VC++ Redist) | Cần .NET Runtime / bundle ~60 MB | ~2 – 5 MB | ~10 – 120 MB |
| **Độ an toàn chạy nền 24/7** | **Rất cao** (RAII tự giải phóng 100% GDI/DWM/Win32/WinHTTP handle) | Dễ rò rỉ handle/UB nếu sơ sót | Phụ thuộc GC | GC giữ heap | Nặng RAM theo thời gian |
| **Xung đột hệ điều hành** | **Không** (100% user-mode tách biệt) | Không | Không | Không | Không |

**Kiến trúc tối ưu tài nguyên**:
- Dùng **1 cửa sổ `WS_EX_LAYERED` duy nhất** cho thanh Dock với `UpdateLayeredWindow` + popup xem trước sử dụng **DWM Thumbnail GPU Compositor** gốc của Windows (0% tải CPU khi hiển thị video/trình duyệt trực tiếp, tự giải phóng handle ngay khi đóng popup).
- Không dùng WebView2/Chromium, không inject DLL vào `explorer.exe`, không sửa file hệ thống, không cài global mouse hook `WH_MOUSE_LL`, không cần quyền Administrator/UAC.

---

## 3. Hướng dẫn cài đặt, nâng cấp & khởi chạy cùng Windows

1. **Cài đặt cố định (Khuyên dùng để không bao giờ bị quay lại bản cũ khi restart)**:
   - Mở `floatdock.exe` → chuột phải vào thanh Dock hoặc khay hệ thống → chọn **`Cài đặt cố định vào hệ thống (Khuyên dùng)`**.
   - Hoặc chạy từ PowerShell:
     ```powershell
     .\floatdock.exe --install
     ```
   - FloatDock sẽ tự tắt bản cũ (nếu có), chép bản mới vào `%LOCALAPPDATA%\FloatDock\floatdock.exe`, cập nhật khóa Startup về đúng đường dẫn duy nhất đó và khởi chạy ngay.
2. **Nâng cấp phiên bản mới**:
   - Chỉ cần tải `floatdock.exe` mới về và chạy `--install` (hoặc chọn `Cài đặt cố định vào hệ thống` trong menu). Ngay cả khi chạy trực tiếp từ thư mục khác, bản mới cũng tự tắt bản cũ đang chạy và tự cập nhật đường dẫn Startup Registry sang vị trí mới.
3. **Bật/tắt các nút tiện ích (Wi-Fi, Bluetooth, Recycle Bin, Xem trước cửa sổ...)**:
   - Chuột phải lên vùng trống thanh Dock hoặc biểu tượng FloatDock ở khay hệ thống → **`Tiện ích & Tác vụ nhanh`** → tích chọn hoặc bỏ chọn từng mục theo ý muốn.
4. **Thay thế Taskbar gốc chỉ với 1 cú nhấp**:
   - Nhấn trực tiếp vào icon **Bật/tắt Taskbar** trên Dock để chuyển ngay giữa **Ẩn Taskbar gốc (tràn 100% full màn hình)** và **Hiện lại Taskbar gốc**.
5. **Ghim ứng dụng mới**: Kéo thả file `.exe` hoặc shortcut `.lnk` trực tiếp vào thanh Dock, hoặc chuột phải vào ứng dụng đang mở → **`Ghim lên Dock`**.

---

## 4. Cấu hình `%APPDATA%\FloatDock\config.json`

```json
{
  "theme": "auto",
  "background_opacity": 75,
  "auto_hide": "smart",
  "taskbar_mode": "coexist",
  "monitor_index": null,
  "hide_all_monitor_taskbars": true,
  "reclaim_taskbar_work_area": true,
  "icon_size": 46.0,
  "magnification": 1.55,
  "magnification_radius": 145.0,
  "bottom_margin": 10.0,
  "pill_padding_x": 12.0,
  "pill_padding_y": 8.0,
  "icon_spacing": 8.0,
  "show_running_dots": true,
  "show_tooltips": true,
  "show_window_previews": true,
  "preview_hover_delay_ms": 420,
  "show_start_button": true,
  "show_wifi_button": true,
  "show_bluetooth_button": true,
  "show_taskbar_toggle_button": true,
  "show_weather_widget": true,
  "show_clock_widget": true,
  "weather_location": "auto",
  "weather_unit": "celsius",
  "show_recycle_bin": true,
  "show_desktop_button": true,
  "pinned_apps": []
}
```

- `background_opacity`: `0` đến `100` (mặc định `75` kính mờ chuẩn macOS; `0` là nền trong suốt hoàn toàn chỉ hiện icon nổi; `100` là nền đặc hoàn toàn).
- `monitor_index`: `null` (mặc định: màn hình chính), hoặc `0`, `1`... để cố định sang một màn hình cụ thể.
- `show_window_previews` / `preview_hover_delay_ms`: bật/tắt xem trước cửa sổ trực tiếp và thời gian giữ chuột (ms, mặc định `420`).
- `weather_location`: `"auto"` (tự định vị), tên thành phố (ví dụ `"Hanoi"`, `"Ho Chi Minh"`), hoặc tọa độ `"21.0285,105.8542"`.
- `weather_unit`: `"celsius"` hoặc `"fahrenheit"`.

---

## 5. Biên dịch từ mã nguồn

```bash
# Chạy unit test & dựng ảnh xem trước
cargo test
cargo run --example render_preview

# Cross-compile sang Windows 64-bit GUI executable
cargo build --release --target x86_64-pc-windows-gnu
```
