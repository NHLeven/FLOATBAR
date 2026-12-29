# FloatDock v0.6.0 — Thanh Taskbar Bồng Bềnh Chuẩn macOS + WinClean RS + SPOTIISLAND v2.0.0 (100% Pure Rust)

**FloatDock** là ứng dụng desktop siêu nhẹ được lập trình **100% bằng ngôn ngữ Rust thuần (`Pure Rust` + Win32 / COM / WinRT Native FFI — không dùng bất kỳ script PowerShell, C#, C++, Python hay WebView/JS rời nào trong ứng dụng)**, tái tạo thanh Dock kính mờ nổi chuẩn macOS kèm **WinClean RS v1.1.0** (Quét & Tối ưu RAM + đồng bộ chặn app ngầm 3 lớp) và **SPOTIISLAND v2.0.0** (Dynamic Media Island đồng bộ Spotify, Karaoke theo giọng hát & Dịch lời Tiếng Việt) trên Windows 10/11 với tiêu chí: **khởi chạy nền từ lúc mở máy, RAM siêu thấp (~4–10 MB), 0.0% CPU khi nghỉ, gói gọn trong 1 màn hình khi dùng đa màn hình, chuyển đổi mượt giữa chế độ trên đỉnh màn hình (Top Island) và đặt ngay kế bên thanh Taskbar (Dock-Adjacent)**.

![FloatDock Dark Theme + WinClean RAM Tile + Dock-Adjacent SPOTIISLAND Preview](preview_dark.png)
![FloatDock Light Theme + WinClean Result + Top Expanded SPOTIISLAND v2.0.0 Preview](preview_light.png)

---

## 1. Tính năng nổi bật (v0.6.0)

1. **Tích hợp WinClean RS v1.1.0 — Quét, Tối ưu RAM & Chặn App Ngầm 3 Lớp (Mới ở v0.6.0)**:
   - **Tile RAM Obsidian thời gian thực trên Dock**: Mặt kính đen tuyền `#050508` với viền xanh băng `#7DD3FC` và đồng hồ tốc độ tròn đổi màu theo ngưỡng tải (`Xanh băng` < 68%, `Vàng` ≥ 68%, `Đỏ` ≥ 85%, `Xanh bạc hà #6EE7B7` khi vừa dọn xong như `-1.2G`).
   - **Tối ưu RAM 1 chạm bằng Win32 Native FFI** (không gọi PowerShell/cmd):
     - **Chuột trái**: `Quét & Tối ưu RAM nhanh (K32EmptyWorkingSet)` — tự động bỏ qua danh sách bảo vệ hệ thống, bộ gõ Tiếng Việt (`UniKey`, `EVKey`, `GoTiengViet`), `FloatDock` và `SpotiIsland`.
     - **Chuột giữa**: `Tối ưu sâu & Đóng app ngầm ngốn RAM` (`RecommendedKill` bloatware 35 mục từ `winclean-rs v1.1.0`).
     - **Chuột phải**: Menu **`Top 8 tiến trình ngốn RAM`** (hiển thị RAM MB, nhãn phân loại `Nên dọn / Chạy ngầm / Đang dùng / Hệ thống`, **Đóng ngay**, **Chặn / Bỏ chặn chạy ngầm 3 lớp** đồng bộ trực tiếp `%LOCALAPPDATA%\WinCleanRS\blocked_apps.json`), tự động tối ưu khi RAM vượt ngưỡng (`Tắt / 80% / 85% / 90%`, cooldown 3 phút), mở nhanh `WinCleanRS.exe` hoặc `Task Manager`.
   - **Đồng bộ chặn 3 lớp & 0.0% CPU khi nghỉ**: Đọc trực tiếp định dạng `blocked_apps.json` của `WinCleanRS`, dùng `CreateToolhelp32Snapshot`, `Registry` và `GlobalMemoryStatusEx` thuần trên luồng nền riêng; tự tắt timer hiển thị kết quả (`TIMER_RAM_RESULT_EXPIRE`) sau 6 giây để **0 timer hoạt động khi nghỉ**.
2. **Đồng bộ SPOTIISLAND v2.0.0 — Vocal Karaoke, Dịch Lời Tiếng Việt & Spicetify Bridge Tự Động (Mới ở v0.6.0)**:
   - **Dịch lời bài hát Tiếng Việt trực tiếp (`A/文`)**: Nút `A/文` ngay trên thanh điều khiển mở rộng chiều cao thẻ thêm `+70 DIP` mượt 60 FPS (nở xuống ở `TopCenter`, nở lên ở `DockAdjacent`), hiển thị song ngữ gốc + bản dịch Tiếng Việt (màu xanh ngọc/mint dễ đọc, batch 20 dòng qua WinHTTP + bộ nhớ đệm 2.500 dòng).
   - **Karaoke chạy chữ theo từng từ & theo giọng hát (`VocalActivityDetector` + `VocalKaraokeTracker`)**: Hỗ trợ Enhanced LRC `<mm:ss.xx>` và `LyricWord[]` từ Spicetify; với lời đồng bộ theo dòng, hệ thống tự tách dải mid/side từ WASAPI Loopback FFT 1024 điểm để quét sáng từng âm tiết (hỗ trợ Tiếng Việt có dấu & CJK/Kana/Hangul) và **tắt hoàn toàn WASAPI khi tạm dừng** để giữ `0.00% CPU`.
   - **Khung lời bài hát cuộn tự do (Scrollable Lyrics Viewport)**: Cuộn chuột `±32 DIP` trong khung lời (ngoài khung vẫn chỉnh âm lượng), kéo thả, bấm dòng để tua, tự động mờ dần 2 mép và hiện nút **`↓ Về câu đang phát`** (tự quay lại sau 8 giây).
   - **Spicetify Bridge v1.1.0 nhúng sẵn & Tự bật/tắt theo Spotify**: `spoti-island-bridge.js` được nhúng trực tiếp trong mã Rust (`EMBEDDED_BRIDGE_JS`, không tạo file `.js`/`.ps1` rời); hỗ trợ **Cài / Sửa kết nối Spicetify Bridge** 1 chạm trong menu chuột phải / khay hệ thống, tùy chọn **`Tự bật/tắt theo Spotify`** (`auto_show_with_spotify`), nhấn giữ nút `-`/`+` âm lượng để lặp mượt và huy hiệu nguồn đồng bộ `Spicetify · Spotify` / `SMTC`.
3. **Kéo & thả sắp xếp thứ tự ứng dụng trực tiếp trên thanh Taskbar (v0.5.1)**:
   - **Sắp xếp mượt cả ứng dụng đã ghim (Pinned) lẫn đang mở (Unpinned)**: nhấn giữ và kéo ngang (ngưỡng kích hoạt `5 px * DPI`, vẫn giữ nguyên click mở/thu nhỏ khi không kéo) để đổi vị trí ứng dụng trực tiếp bằng hiệu ứng trượt nhường chỗ lò xo 60 FPS (**neighbor glide**).
   - **Hiển thị trực quan khi kéo**: icon đang kéo nổi lên trên cùng với bóng đổ mềm sâu hơn, tự tạo **ô kính chờ (`drag drop slot well`)** tại vị trí đích, ẩn tạm tooltip/preview để không che tầm nhìn và giữ vầng sáng cong **hover bulge** trượt theo icon đang kéo.
   - **Kéo để ghim (Auto-Pin Drop chuẩn macOS)**: kéo một ứng dụng đang chạy chưa ghim vượt qua vạch ngăn cách `sep:running` sang khu vực đã ghim để **tự động ghim ngay tại đúng vị trí thả**, đồng bộ lưu icon thật và giữ nguyên thứ tự.
   - **Lưu vĩnh viễn & 0 `EnumWindows` khi kéo**: thứ tự ứng dụng đã ghim được lưu tự động vào `%APPDATA%\FloatDock\config.json` khi thả chuột; toàn bộ quá trình kéo dùng cache nhóm cửa sổ sẵn có và hoãn làm mới nền cho tới khi thả để icon không bị nhảy dưới con trỏ.
4. **SPOTIISLAND Hai Vị Trí Hiển Thị Linh Hoạt (`TopCenter` ↔ `DockAdjacent`)**:
   - **Kế bên Taskbar (`dock_adjacent`)**: Nằm gọn ngay cạnh phải hoặc cạnh trái của thanh FloatDock, đồng bộ hoàn toàn chiều cao, bo góc, giao diện Dark/Light Glass, độ trong suốt nền `0%–100%` và trượt ẩn/hiện đồng bộ theo Auto-Hide của Dock; tự động đảo bên hoặc thu gọn để **không bao giờ tràn sang màn hình phụ**.
   - **Đỉnh màn hình (`top_center`)**: Nổi giữa cạnh trên màn hình hiện tại, nở hướng xuống dưới khi bấm vào, hỗ trợ tự ẩn thông minh khi mở ứng dụng toàn màn hình (Fullscreen).
   - **Chuyển đổi tức thì 3 cách**: nút đổi vị trí `↑ / ↓`, kéo & thả (`Drag-to-Snap`), hoặc menu chuột phải / khay hệ thống.
5. **100% Mã nguồn Rust thuần (`Pure Rust`) & Hiệu ứng Hover Liquid-Glass**:
   - Toàn bộ kiến trúc (`src/**/*.rs`, `build.rs`, `Cargo.toml`) viết 100% bằng **Rust** (Win32 Kernel, GDI/GDI+, DWM, Shell COM, Core Audio COM, WASAPI, WinHTTP và WinRT qua FFI an toàn RAII; không dùng thư viện crate bên thứ 3 mới).
   - Hiệu ứng vồng cong **Gaussian liquid-glass arch**, đồng bộ âm thanh 2 chiều thời gian thực, tiện ích Hệ thống (Pin / CPU • RAM), chụp màn hình `Win+Shift+S`, Clipboard `Win+V`, xem trước cửa sổ DWM GPU, tương thích hoàn hảo Xbox / Spotify / UWP và thay thế gọn Taskbar gốc trên đa màn hình.

---

## 2. Kiến trúc 100% Pure Rust tối ưu tài nguyên

| Tiêu chí | **FloatDock v0.6.0 (100% Pure Rust + Win32/COM/WinRT)** | C++ / Win32 | C# / WPF / WinUI 3 | Tauri / Electron / Python |
|---|---|---|---|---|
| **RAM khi chạy nền** | **~4 – 10 MB** (tự cắt working set khi nghỉ) | ~4 – 9 MB | ~45 – 120 MB (.NET CLR) | ~100 – 350 MB (WebView2 / Chromium / VM) |
| **CPU khi không di chuột / tạm dừng nhạc** | **0.0%** (COM/WinRT/WinEvent callback, tắt timer & WASAPI khi nghỉ) | 0.0% | ~0.1 – 0.5% | ~0.5 – 2.0% |
| **Kích thước file `.exe`** | **~1.6 MB** (1 file thực thi gốc duy nhất, không cần cài runtime) | ~400 KB (cần VC++ Redist) | Cần .NET Runtime / ~60 MB | ~10 – 120 MB |
| **Độ an toàn chạy nền 24/7** | **Rất cao** (RAII & Atomic COM ref-count tự giải phóng 100% tài nguyên) | Dễ rò rỉ handle/COM nếu sơ sót | Phụ thuộc GC | Nặng RAM theo thời gian |

---

## 3. Hướng dẫn sử dụng & nâng cấp nhanh

1. **Cài đặt cố định vào hệ thống**:
   - Mở `floatdock.exe` → chuột phải lên Dock hoặc icon khay hệ thống → chọn **`Cài đặt cố định vào hệ thống (Khuyên dùng)`** (hoặc chạy `floatdock.exe --install`).
2. **Thao tác nhanh trên nút Tối ưu RAM (WinClean RS)**:
   - **Chuột trái**: Quét & tối ưu RAM nhanh (`EmptyWorkingSet`), hiển thị số MB/GB vừa giải phóng (ví dụ `-1.2G`) trong 6 giây.
   - **Chuột giữa**: Tối ưu sâu & đóng các app ngầm bloatware (`RecommendedKill`).
   - **Chuột phải**: Xem `Top 8 tiến trình ngốn RAM`, đóng hoặc chặn/bỏ chặn chạy ngầm 3 lớp, đặt ngưỡng tự động tối ưu (`Tắt / 80% / 85% / 90%`), đồng bộ `blocked_apps.json`, hoặc mở `WinCleanRS.exe` / `Task Manager`.
3. **Sắp xếp lại ứng dụng trên Dock (Kéo & thả)**:
   - Nhấn giữ chuột trái vào bất kỳ icon ứng dụng nào và kéo sang trái/phải để đổi thứ tự; các icon kế cận tự trượt nhường chỗ mượt mà và lưu tự động vào `config.json`.
   - Kéo một ứng dụng đang chạy chưa ghim vượt sang trái vạch ngăn cách để ghim trực tiếp tại vị trí mong muốn.
4. **Thao tác nhanh trên SPOTIISLAND v2.0.0**:
   - **Nhấn chuột trái (1 lần)**: Mở rộng / thu gọn thẻ điều khiển đầy đủ (ảnh bìa, lời bài hát karaoke cuộn được, nút **`A/文`** dịch Tiếng Việt, thanh tua, Like/Shuffle/Play/Repeat, thanh âm lượng nhấn giữ `-`/`+`).
   - **Cuộn chuột**: Trên khung lời để cuộn câu hát; ngoài khung lời để tăng/giảm âm lượng.
   - **Nhấp đúp (Double-click)**: Đưa cửa sổ Spotify lên trước (hoặc tự khởi chạy Spotify nếu đang đóng).
   - **Nút mũi tên `↑ / ↓`** hoặc **Kéo & thả**: Chuyển ngay giữa **Đỉnh màn hình (`Top Island`)** và **Ngay kế bên Taskbar (`Dock-Adjacent` Trái/Phải)**.
   - **Nhấn chuột phải**: Mở menu tùy chọn (Bật/tắt dịch lời `A/文`, `Tự bật/tắt theo Spotify`, `Cài / Sửa kết nối Spicetify Bridge`).
5. **Thao tác nhanh trên nút Âm thanh & Hệ thống**:
   - **Nút Âm thanh**: Cuộn chuột tăng/giảm âm lượng • Chuột giữa Tắt/Bật tiếng • Chuột trái mở bảng Âm thanh Windows • Chuột phải **đổi thiết bị Loa / Tai nghe / Bluetooth**.
   - **Nút Hệ thống (Pin / CPU • RAM)**: Chuột trái mở Quick Settings (`Win+A`) • Chuột giữa chụp màn hình (`Win+Shift+S`) • Chuột phải mở các tác vụ hệ thống.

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
  "media_island": {
    "enabled": true,
    "placement": "dock_adjacent",
    "dock_side": "right",
    "top_margin": 10.0,
    "show_lyrics": true,
    "translate_lyrics": false,
    "translation_language": "vi",
    "auto_show_with_spotify": false,
    "hide_when_spotify_visible": false,
    "hide_in_fullscreen": true,
    "spicetify_port": 29741
  },
  "ram_cleaner": {
    "show_button": true,
    "auto_trim_threshold_pct": 0,
    "enforce_blocked_apps": true
  },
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
