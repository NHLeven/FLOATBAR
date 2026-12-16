# FloatDock v0.3.0 — Thanh Taskbar Bồng Bềnh Chuẩn macOS Cho Windows

**FloatDock** là ứng dụng desktop nhẹ viết hoàn toàn bằng **Rust + Win32 Native API**, tái tạo thanh Dock kính mờ nổi chuẩn macOS trên Windows 10/11 với tiêu chí: **khởi chạy nền từ lúc mở máy, RAM siêu thấp (~4–9 MB), 0% CPU khi nghỉ, hiển thị gọn trên 1 màn hình khi dùng đa màn hình, đầy đủ Start / Wi-Fi / Bluetooth / Thời tiết / Đồng hồ, xem trước cửa sổ trực tiếp khi giữ chuột và hỗ trợ thay thế hoàn toàn Taskbar gốc của Windows**.

![FloatDock Dark Theme Preview](preview_dark.png)
![FloatDock Light Theme Preview](preview_light.png)

---

## 1. Tính năng nổi bật (v0.3.0)

1. **Xem trước trực tiếp cửa sổ/tab khi giữ chuột lâu (Live Window Previews — Mới ở v0.3.0)**:
   - Giữ chuột trên bất kỳ biểu tượng ứng dụng đang mở nào (~`420ms`, tùy chỉnh qua `preview_hover_delay_ms`) sẽ hiện popup thẻ kính **xem trước trực tiếp theo thời gian thực (DWM GPU Live Thumbnails)** của tất cả cửa sổ đang mở thuộc ứng dụng đó.
   - Rê chuột lên thẻ xem trước để chọn mở nhanh đúng cửa sổ cần tìm, hoặc bấm nút `×` (hay chuột giữa) ngay góc thẻ để đóng riêng từng cửa sổ mà không cần mở lên.
   - Bật/tắt nhanh trong menu **`Tiện ích & Tác vụ nhanh → Xem trước cửa sổ khi giữ chuột`**.
2. **Giữ cố định tuyệt đối vị trí các icon khi mở hoặc chuyển cửa sổ (Mới ở v0.3.0)**:
   - Đồng bộ khóa ứng dụng chuẩn (`canonical_app_key` + đọc đích shortcut `.lnk`): mở ứng dụng đã ghim (kể cả `wt.exe` ↔ `WindowsTerminal.exe`, `Settings`, `.lnk`) luôn khớp ngay tại vị trí đã ghim, không sinh icon trùng làm xê dịch thanh Dock.
   - Duy trì thứ tự phiên cố định (`stabilize_running_groups`) cho cả các ứng dụng chưa ghim và thứ tự thẻ xem trước cửa sổ, bất chấp thay đổi Z-order của Windows khi chuyển tab/cửa sổ.
3. **Thay thế Taskbar gốc tràn 100% full màn hình, không còn khoảng trống bên dưới (Fix triệt để ở v0.3.0)**:
   - Thu hồi toàn bộ vùng `WorkArea` (`SPI_SETWORKAREA`) trên **tất cả các màn hình** (chính và phụ) kết hợp đồng bộ trạng thái AppBar (`ABM_SETSTATE`) và tự căn lại các cửa sổ đang phóng to (`IsZoomed`), đảm bảo mở cửa sổ full màn hình tràn sát đáy màn hình 100%, không bao giờ bị hở dải trống Taskbar bên dưới.
   - Có sẵn **Nút bật/tắt nhanh Taskbar Windows** ngay trên thanh Dock và tự khôi phục nguyên trạng Taskbar + WorkArea trên mọi màn hình khi tắt chế độ, thoát app hoặc chạy `--restore-taskbar`.
4. **Tác vụ nhanh: Windows Start, Mạng Wi-Fi, Bluetooth & Tùy chỉnh bật/tắt Thùng rác (Mới ở v0.3.0)**:
   - **Mạng Wi-Fi nhanh**: Nhấn trái mở trực tiếp bảng chọn & kết nối mạng Wi-Fi gốc của Windows (`ms-availablenetworks:`); nhấn phải để mở `Cài đặt Wi-Fi`, `Quick Settings (Win+A)`, `Mạng & Internet` hoặc ẩn nút khỏi Dock.
   - **Thùng rác (Recycle Bin)**: Hỗ trợ bật/tắt hiển thị trong **`Tiện ích & Tác vụ nhanh → Thùng rác (Recycle Bin)`**; chuột phải vào Thùng rác có thêm **`Dọn sạch Thùng rác...`** và **`Ẩn Thùng rác khỏi Dock`**.
   - **Windows Start & Bluetooth nhanh**: Đầy đủ menu chuột trái/chuột phải tiện lợi.
5. **Khóa chặt hiển thị trên 1 màn hình duy nhất + Widget Thời tiết & Đồng hồ + Cài đặt cố định `--install`**:
   - Khóa hiển thị thanh Dock và popup xem trước gọn trong 1 màn hình đã chọn khi dùng 2+ màn hình.
   - Widget Thời tiết (`winhttp.dll`) và Đồng hồ/Ngày tiếng Việt (`0.00% CPU` khi nghỉ).
   - Tự đồng bộ đường dẫn Startup Registry và hỗ trợ `floatdock.exe --install` cài cố định vào `%LOCALAPPDATA%\FloatDock\floatdock.exe`.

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
