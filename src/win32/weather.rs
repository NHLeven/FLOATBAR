use crate::weather::{
    parse_geocoding_json, parse_ipwho_json, parse_lat_lon_literal, parse_open_meteo_json,
    ClockSnapshot, WeatherInfo,
};
use crate::win32::to_wide;
use std::ffi::c_void;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{HWND, LPARAM, SYSTEMTIME, WPARAM};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_APP_WEATHER_UPDATED: u32 = 0x8003; // WM_APP + 3

const MAX_HTTP_BYTES: usize = 64 * 1024;

struct OwnedHinternet(*mut c_void);

impl Drop for OwnedHinternet {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub fn query_local_clock() -> ClockSnapshot {
    unsafe {
        let mut st: SYSTEMTIME = zeroed();
        GetLocalTime(&mut st);
        ClockSnapshot::from_parts(
            st.wYear,
            st.wMonth,
            st.wDay,
            st.wDayOfWeek,
            st.wHour,
            st.wMinute,
        )
    }
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

fn https_get(host: &str, path: &str) -> Option<String> {
    unsafe {
        let ua = to_wide("FloatDock/0.2");
        let mut session = OwnedHinternet(WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ));
        if session.0.is_null() {
            session = OwnedHinternet(WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                null(),
                null(),
                0,
            ));
        }
        if session.0.is_null() {
            return None;
        }

        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 8000);

        let host_w = to_wide(host);
        let conn = OwnedHinternet(WinHttpConnect(
            session.0,
            host_w.as_ptr(),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ));
        if conn.0.is_null() {
            return None;
        }

        let verb_w = to_wide("GET");
        let path_w = to_wide(path);
        let req = OwnedHinternet(WinHttpOpenRequest(
            conn.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return None;
        }

        if WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0 {
            return None;
        }
        if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
            return None;
        }

        let mut body = Vec::with_capacity(4096);
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req.0, &mut avail) == 0 || avail == 0 {
                break;
            }
            let chunk_len = (avail as usize).min(MAX_HTTP_BYTES.saturating_sub(body.len()));
            if chunk_len == 0 {
                break;
            }
            let mut buf = vec![0u8; chunk_len];
            let mut read: u32 = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr() as *mut _, chunk_len as u32, &mut read) == 0
                || read == 0
            {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
            if body.len() >= MAX_HTTP_BYTES {
                break;
            }
        }

        String::from_utf8(body).ok()
    }
}

pub fn fetch_weather_blocking(location_pref: &str) -> Option<WeatherInfo> {
    let pref = location_pref.trim();
    let (label, lat, lon) = if let Some((lat, lon)) = parse_lat_lon_literal(pref) {
        ("Local".to_string(), lat, lon)
    } else if pref.is_empty() || pref.eq_ignore_ascii_case("auto") {
        let ip_body = https_get("ipwho.is", "/?fields=success,city,region,country,latitude,longitude")?;
        parse_ipwho_json(&ip_body)?
    } else {
        let encoded = percent_encode_query(pref);
        let geo_path = format!("/v1/search?name={encoded}&count=1&language=vi&format=json");
        let geo_body = https_get("geocoding-api.open-meteo.com", &geo_path)?;
        parse_geocoding_json(&geo_body)?
    };

    let met_path = format!(
        "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code,is_day&timezone=auto"
    );
    let met_body = https_get("api.open-meteo.com", &met_path)?;
    parse_open_meteo_json(&met_body, label)
}

pub fn spawn_weather_refresh(
    hwnd: HWND,
    location_pref: String,
    shared: Arc<Mutex<WeatherInfo>>,
) {
    let hwnd_val = hwnd as isize;
    std::thread::spawn(move || {
        let fetched = fetch_weather_blocking(&location_pref);
        {
            if let Ok(mut guard) = shared.lock() {
                if let Some(info) = fetched {
                    *guard = info;
                } else if guard.loading {
                    *guard = WeatherInfo::offline();
                }
            }
        }
        let target = hwnd_val as HWND;
        if !target.is_null() {
            unsafe {
                PostMessageW(target, WM_APP_WEATHER_UPDATED, 0 as WPARAM, 0 as LPARAM);
            }
        }
    });
}
