# FloatDock v0.4.0 — Thanh Taskbar Bồng Bềnh Chuẩn macOS Cho Windows (100% Pure Rust)

**FloatDock** là ứng dụng desktop siêu nhẹ được lập trình **100% bằng ngôn ngữ Rust thuần (`Pure Rust` + Win32 / COM Native FFI — không dùng bất kỳ script PowerShell, C#, C++, Python hay WebView/JS nào trong ứng dụng)**, tái tạo thanh Dock kính mờ nổi chuẩn macOS trên Windows 10/11 với tiêu chí: **khởi chạy nền từ lúc mở máy, RAM siêu thấp (~4–9 MB), 0.0% CPU khi nghỉ, hiển thị gọn trên 1 màn hình khi dùng đa màn hình, hiệu ứng thanh Dock nổi sóng & phát sáng theo vị trí chuột, đồng bộ âm thanh hệ thống hai chiều thời gian thực & đổi thiết bị loa/tai nghe 1 chạm, theo dõi Pin/CPU/RAM + tiện ích hệ thống nhanh**.

![FloatDock Dark Theme Preview](preview_dark.png)
![FloatDock Light Theme Preview](preview_light.png)

---

## 1. Tính năng nổi bật (v0.4.0)

1. **100% Mã nguồn Rust thuần (`Pure Rust`)**:
   - Toàn bộ kiến trúc ứng dụng (`src/**/*.rs`, `build.rs`, `Cargo.toml`) được viết 100% bằng **Rust** (giao tiếp trực tiếp với Windows Kernel, GDI/GDI+, DWM, Shell COM và Core Audio COM qua FFI an toàn RAII; hoàn toàn không gọi PowerShell, `cmd.exe` hay `rundll32.exe`).
2. **Hiệu ứng Hover làm nổi khúc thanh Taskbar tại ứng dụng đang trỏ chuột (Mới ở v0.4.0)**:
   - Khi rê chuột tới bất kỳ ứng dụng hay tiện ích nào, không chỉ icon phóng đại mượt kiểu macOS mà **chính khúc thanh kính mờ (taskbar pill) bên dưới ứng dụng đó cũng nhô vồng lên mềm mại (Gaussian liquid-glass arch)**, kết hợp **vầng sáng spotlight kính mờ + viền phản quang đỉnh sóng + đế kính sáng (illuminated slot pedestal)** ôm sát dưới chân ứng dụng.
   - Chuyển động lò xo mượt 60 FPS khi lướt ngang qua các icon và tự hạ phẳng êm ái khi rời chuột (có thể bật/tắt nhanh trong menu **`Giao diện & Hiệu ứng`** → `hover_pill_bulge`).
3. **Đồng bộ Âm thanh đang dùng 2 chiều thời gian thực & Đổi thiết bị phát 1 chạm (Mới ở v0.4.0)**:
   - Kết nối trực tiếp **Windows Core Audio COM** (`IMMDeviceEnumerator`, `IMMNotificationClient`, `IAudioEndpointVolume`, `IAudioEndpointVolumeCallback`, `IPolicyConfig`) theo cơ chế **100% hướng sự kiện (0.00% CPU khi nghỉ)**:
     - Tự động đồng bộ tức thì mức `%` âm lượng, trạng thái `Mute` và thiết bị phát mặc định ngay khi bạn bấm phím cứng âm lượng trên bàn phím/tai nghe, đổi tai nghe Bluetooth/USB hoặc chỉnh trong Windows.
     - **Cuộn con lăn chuột** trực tiếp trên nút Âm thanh của Dock để tăng/giảm âm lượng mượt mà (`±4%` mỗi nấc), **nhấn chuột giữa** để Tắt/Bật tiếng tức thì (`Mute`), **nhấn chuột trái** mở bảng Âm thanh nhanh của Windows.
     - **Nhấn chuột phải** vào nút Âm thanh để **chuyển đổi ngay thiết bị đầu ra đang dùng** (Loa ngoài, Tai nghe, Bluetooth, màn hình HDMI...), chọn mức âm lượng nhanh (`100% / 75% / 50% / 25%`), điều khiển nhạc (`Play/Pause`, `Next`, `Previous`) hoặc mở `Volume Mixer`.
4. **Tiện ích Hệ thống thông minh (Pin & Sạc / CPU & RAM, Chụp màn hình, Clipboard, Đa màn hình)**:
   - Tự động nhận diện **Laptop** (hiển thị `% Pin` + tia sét trạng thái sạc thời gian thực qua `WM_POWERBROADCAST`) hoặc **PC để bàn** (hiển thị `% RAM` + thông số `CPU % • RAM GB` qua `GetSystemTimes` & `GlobalMemoryStatusEx`).
   - Menu chuột phải tích hợp đầy đủ tác vụ hệ thống 1 chạm: **Chụp màn hình (`Win+Shift+S`)**, **Lịch sử Clipboard (`Win+V`)**, **Chế độ chiếu đa màn hình (`Win+P`)**, **Ánh sáng ban đêm (Night Light)**, **Cài đặt Màn hình / Nguồn & Pin / Dung lượng ổ đĩa**, **Task Manager**, **Khóa máy nhanh (`LockWorkStation`)**, cùng tùy chọn hiển thị nút **Chụp màn hình riêng** ngay trên Dock.
5. **Tương thích hoàn hảo Xbox / Spotify / Store (UWP & MSIXVC) + Độ trong suốt nền 0%–100% + Xem trước cửa sổ DWM**:
   - Giữ nguyên icon Xbox/UWP khi thu nhỏ (`DWMWA_CLOAKED` + `PKEY_AppUserModel_ID`), trích xuất icon gốc từ `FOLDERID_AppsFolder` + cache đĩa `%APPDATA%\FloatDock\icons\`, tùy chỉnh nền trong suốt `0%–100%`, xem trước trực tiếp cửa sổ DWM GPU khi giữ chuột và thay thế gọn Taskbar gốc trên hệ thống đa màn hình.

---

## 2. Kiến trúc 100% Pure Rust tối ưu tài nguyên

| Tiêu chí | **FloatDock (100% Pure Rust + Win32/COM)** | C++ / Win32 | C# / WPF / WinUI 3 | Tauri / Electron / Python |
|---|---|---|---|---|
| **RAM khi chạy nền** | **~4 – 9 MB** (tự cắt working set khi nghỉ) | ~4 – 9 MB | ~45 – 120 MB (.NET CLR) | ~100 – 350 MB (WebView2 / Chromium / VM) |
| **CPU khi không di chuột** | **0.0%** (COM/WinEvent callback, tắt timer khi đứng yên) | 0.0% | ~0.1 – 0.5% | ~0.5 – 2.0% |
| **Kích thước file `.exe`** | **~900 KB** (1 file thực thi gốc duy nhất, không cần cài runtime) | ~400 KB (cần VC++ Redist) | Cần .NET Runtime / ~60 MB | ~10 – 120 MB |
| **Độ an toàn chạy nền 24/7** | **Rất cao** (RAII & Atomic COM ref-count tự giải phóng 100% tài nguyên) | Dễ rò rỉ handle/COM nếu sơ sót | Phụ thuộc GC | Nặng RAM theo thời gian |

---

## 3. Hướng dẫn sử dụng & nâng cấp nhanh

1. **Cài đặt cố định vào hệ thống**:
   - Mở `floatdock.exe` → chuột phải lên Dock hoặc icon khay hệ thống → chọn **`Cài đặt cố định vào hệ thống (Khuyên dùng)`** (hoặc chạy `floatdock.exe --install`).
2. **Thao tác nhanh trên nút Âm thanh & Hệ thống**:
   - **Nút Âm thanh**: Cuộn chuột để tăng/giảm âm lượng • Chuột giữa để Tắt/Bật tiếng • Chuột trái mở bảng Âm thanh Windows • Chuột phải để **đổi thiết bị Loa / Tai nghe / Bluetooth** & điều khiển nhạc.
   - **Nút Hệ thống (Pin / CPU • RAM)**: Chuột trái mở Trung tâm điều khiển nhanh (`Win+A`) • Chuột giữa chụp màn hình ngay (`Win+Shift+S`) • Chuột phải xem chi tiết `CPU • RAM • Pin` và mở Clipboard, Đa màn hình, Night Light, Nguồn điện, Task Manager, Khóa máy.
3. **Tùy biến giao diện & tiện ích**:
   - Chuột phải lên thanh Dock → **`Giao diện & Hiệu ứng`** để đổi Dark/Light Glass hoặc bật/tắt **Hiệu ứng nổi & phát sáng khúc thanh Dock khi rê chuột**.
   - Vào **`Độ trong suốt nền Dock`** để chỉnh từ `0%` (chỉ nổi icon) đến `100%`, hoặc vào **`Tiện ích & Tác vụ nhanh`** để bật/tắt từng nút tiện ích.

---

## 4. Cấu hình `%APPDATA%\FloatDock\config.json`

```json
{
  "theme": "auto",
  "background_opacity": 75,
  "hover_pill_bulge": true,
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
  "show_volume_button": true,
  "show_system_utility_button": true,
  "show_screenshot_button": false,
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

---

## 5. Biên dịch từ mã nguồn Rust

```bash
# Chạy kiểm thử đơn vị & kết xuất ảnh xem trước
cargo test
cargo run --example render_preview

# Biên dịch bản phát hành Windows 64-bit GUI (.exe độc lập)
cargo build --release --target x86_64-pc-windows-gnu
```

