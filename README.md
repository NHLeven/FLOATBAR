# FloatDock v0.2.1 — Thanh Taskbar Bồng Bềnh Chuẩn macOS Cho Windows

**FloatDock** là ứng dụng desktop nhẹ viết hoàn toàn bằng **Rust + Win32 Native API**, tái tạo thanh Dock kính mờ nổi chuẩn macOS trên Windows 10/11 với tiêu chí: **khởi chạy nền từ lúc mở máy, RAM siêu thấp (~4–9 MB), 0% CPU khi nghỉ, hiển thị gọn trên 1 màn hình khi dùng đa màn hình, đầy đủ Start / Bluetooth / Thời tiết / Đồng hồ và hỗ trợ thay thế Taskbar gốc của Windows**.

![FloatDock Dark Theme Preview](preview_dark.png)
![FloatDock Light Theme Preview](preview_light.png)

---

## 1. Tính năng nổi bật (v0.2.1)

1. **Khóa chặt hiển thị trên 1 màn hình duy nhất khi dùng 2+ màn hình**:
   - Liệt kê màn hình qua `EnumDisplayMonitors`, mặc định hiển thị duy nhất trên **Màn hình chính**, hoặc chọn đích danh **Màn hình 1 / Màn hình 2...** trong menu chuột phải (`Màn hình hiển thị (1 màn hình)`).
   - Tự động thu gọn kích thước theo tỷ lệ nếu mở quá nhiều ứng dụng để thanh Dock không bao giờ tràn sang màn hình bên cạnh.
   - Cơ chế tự động ẩn thông minh (`Smart`) kiểm tra chính xác cả chiều ngang và chiều dọc trên đúng màn hình đang gắn Dock.
2. **Tác vụ mặc định: Nút Windows Start & Bluetooth nhanh**:
   - **Windows Start** (góc trái Dock): Nhấn trái để mở Start Menu (`Win`); nhấn phải để mở nhanh `Start Menu`, `Quick Settings (Win+A)`, `Cài đặt Windows`, `Task Manager`, `Khóa máy`.
   - **Bluetooth nhanh**: Nhấn trái mở trực tiếp trang kết nối Bluetooth (`ms-settings:bluetooth` — hoạt động ổn định cả khi ẩn Taskbar Windows); nhấn phải để truy cập `Quick Settings (Win+A)`, `Kết nối âm thanh / Chiếu màn hình (Win+K)`, `Wi-Fi`, `Âm thanh`.
3. **Widget mini Thời tiết & Đồng hồ / Ngày tháng**:
   - **Thời tiết**: Biểu tượng trời động theo điều kiện thực tế (nắng, đêm quang, ít mây, mưa, giông, tuyết) kèm nhiệt độ (`28°`). Lấy dữ liệu qua `winhttp.dll` tích hợp sẵn của Windows (tự định vị IP hoặc theo thành phố/tọa độ cấu hình, làm mới mỗi 30 phút, hoàn toàn an toàn khi offline).
   - **Đồng hồ & Ngày**: Thẻ kính gọn hiển thị `HH:MM` và `DD/MM`, chỉ vẽ lại khi đổi phút (`0.00% CPU`). Rê chuột xem thứ/ngày đầy đủ tiếng Việt; nhấn trái để mở **Lịch & Thông báo (`Win+N`)**.
4. **Tối ưu thay thế Taskbar gốc + Nút bật/tắt nhanh Taskbar Windows**:
   - Có sẵn **Nút bật/tắt nhanh Taskbar Windows** ngay trên thanh Dock: nhấn 1 lần để ẩn hoặc hiện lại Taskbar gốc của Windows ngay lập tức (icon sáng xanh khi đang hiện, gạch chéo cam khi đang ẩn).
   - Khi bật chế độ thay thế (`HideTaskbar`): tự động thu hồi vùng trống bên dưới cửa sổ phóng to bằng `SPI_SETWORKAREA` (`reclaim_taskbar_work_area`), tự ẩn lại nếu `explorer.exe` tự bật lại Taskbar, và **luôn khôi phục nguyên trạng Taskbar + WorkArea** khi tắt chế độ, thoát ứng dụng, tắt máy hay chạy `--restore-taskbar`.
   - Hiển thị **chấm đôi** cho ứng dụng mở nhiều cửa sổ, kèm danh sách chuyển từng cửa sổ khi chuột phải; cải thiện chuyển tiêu điểm cửa sổ (`AttachThreadInput` + `BringWindowToTop`).
5. **Cơ chế cài đặt & đồng bộ bản mới khi khởi động lại (Mới ở v0.2.1)**:
   - Tự động đóng tiến trình bản cũ đang chạy khi bạn mở bản `floatdock.exe` mới hơn ở thư mục khác, đồng thời tự cập nhật đường dẫn Startup Registry (`HKCU\...\Run\FloatDock`) và dọn shortcut trùng trong thư mục Startup cũ.
   - Hỗ trợ lệnh `floatdock.exe --install` hoặc menu **`Cài đặt cố định vào hệ thống (Khuyên dùng)`** để cài cố định về một đường dẫn duy nhất `%LOCALAPPDATA%\FloatDock\floatdock.exe`.

---

## 2. Phân tích lựa chọn ngôn ngữ tối ưu

| Tiêu chí | **Rust + Win32 Native (Lựa chọn)** | C++ / Win32 | C# / WPF / WinUI 3 | Go + Win32 | Tauri / Electron / Python |
|---|---|---|---|---|---|
| **RAM khi chạy nền** | **~4 – 9 MB** (tự cắt working set khi nghỉ) | ~4 – 9 MB | ~45 – 120 MB (.NET CLR) | ~12 – 25 MB (GC heap) | ~100 – 350 MB (WebView2 / Chromium / VM) |
| **CPU khi không di chuột** | **0.0%** (event-driven, tắt timer khi đứng yên) | 0.0% | ~0.1 – 0.5% | ~0.1% (GC background) | ~0.5 – 2.0% |
| **Kích thước file `.exe`** | **~624 KB** (1 file duy nhất, không cần cài runtime) | ~350 KB (có thể cần VC++ Redist) | Cần .NET Runtime / bundle ~60 MB | ~2 – 5 MB | ~10 – 120 MB |
| **Độ an toàn chạy nền 24/7** | **Rất cao** (RAII tự giải phóng 100% GDI/Win32/WinHTTP handle) | Dễ rò rỉ handle/UB nếu sơ sót | Phụ thuộc GC | GC giữ heap | Nặng RAM theo thời gian |
| **Xung đột hệ điều hành** | **Không** (100% user-mode tách biệt) | Không | Không | Không | Không |

**Kiến trúc tối ưu tài nguyên**:
- Dùng **1 cửa sổ `WS_EX_LAYERED` duy nhất** với `UpdateLayeredWindow` + bộ vẽ **Premultiplied BGRA32 SDF** viết thuần bằng Rust trên 1 vùng đệm `CreateDIBSection` duy nhất (~700 KB) + cache icon tối đa 64 ứng dụng (~1 MB).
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
3. **Bật/tắt khởi chạy cùng Windows thủ công**:
   - Chuột phải lên biểu tượng FloatDock ở khay hệ thống → **`Khởi chạy cùng Windows`**, hoặc chạy `floatdock.exe --install-startup` / `--uninstall-startup` / `--restore-taskbar`.
4. **Thay thế Taskbar gốc chỉ với 1 cú nhấp**:
   - Nhấn trực tiếp vào icon **Bật/tắt Taskbar** (biểu tượng màn hình có thanh dưới cùng) trên Dock để chuyển ngay giữa **Ẩn Taskbar gốc** và **Hiện lại Taskbar gốc**.
   - Nếu muốn giữ Taskbar ở màn hình phụ và chỉ ẩn ở màn hình chính có Dock: chuột phải vào icon Bật/tắt Taskbar → bỏ chọn **`Ẩn trên tất cả màn hình`**.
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
  "show_start_button": true,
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
