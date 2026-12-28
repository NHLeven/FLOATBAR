use crate::model::AudioSnapshot;
use crate::win32::windows::launch_app;
use crate::win32::to_wide;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_LCONTROL, VK_LWIN,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_APP_AUDIO_CHANGED: u32 = 0x8004; // WM_APP + 4

const E_RENDER: u32 = 0;
const E_CONSOLE: u32 = 0;
const E_MULTIMEDIA: u32 = 1;
const E_COMMUNICATIONS: u32 = 2;
const DEVICE_STATE_ACTIVE: u32 = 0x0000_0001;
const STGM_READ: u32 = 0;
const VT_LPWSTR: u16 = 31;

const S_OK: HRESULT = 0;
const E_NOINTERFACE: HRESULT = 0x8000_4002u32 as i32;
const E_POINTER: HRESULT = 0x8000_4003u32 as i32;

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const CLSID_MM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const IID_IMM_DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
const IID_IAUDIO_ENDPOINT_VOLUME: GUID = GUID::from_u128(0x5cdf2c82_841e_4546_9722_0cf74078229a);
const IID_IAUDIO_ENDPOINT_VOLUME_CALLBACK: GUID =
    GUID::from_u128(0x657804fa_d6ad_4496_8a60_352752af4f89);
const IID_IMM_NOTIFICATION_CLIENT: GUID = GUID::from_u128(0x7991eec9_7e89_4d85_8390_6c703cec60c0);

// Undocumented-but-stable Windows Audio PolicyConfig COM interfaces (Win7..Win11)
// used by system sound switchers to change default audio output endpoint in 1 click.
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
const IID_IPOLICY_CONFIG_VISTA: GUID = GUID::from_u128(0x568b9108_44bf_40b4_9006_86afe5b5a620);

// Unique context GUID so FloatDock can distinguish external volume changes if needed.
const FLOATDOCK_AUDIO_CTX: GUID = GUID::from_u128(0x94c19a7e_63b0_4b84_9e1c_77f10a7d0400);

#[link(name = "ole32")]
extern "system" {
    fn PropVariantClear(pvar: *mut RawPropVariant) -> HRESULT;
}

#[link(name = "ntdll")]
extern "system" {
    fn RtlGetVersion(lp_version_information: *mut RawOsVersionInfoW) -> i32;
}

#[repr(C)]
struct RawOsVersionInfoW {
    dw_os_version_info_size: u32,
    dw_major_version: u32,
    dw_minor_version: u32,
    dw_build_number: u32,
    dw_platform_id: u32,
    sz_csd_version: [u16; 128],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PropertyKey {
    fmtid: GUID,
    pid: u32,
}

const PKEY_DEVICE_FRIENDLY_NAME: PropertyKey = PropertyKey {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

#[repr(C)]
struct RawPropVariant {
    vt: u16,
    w_reserved1: u16,
    w_reserved2: u16,
    w_reserved3: u16,
    ptr_val: *mut u16,
    extra_pad: u64,
}

#[repr(C)]
struct IPropertyStoreVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_count: usize,
    get_at: usize,
    get_value:
        unsafe extern "system" fn(*mut c_void, *const PropertyKey, *mut RawPropVariant) -> HRESULT,
}

#[repr(C)]
struct IMMDeviceEnumeratorVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    enum_audio_endpoints:
        unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> HRESULT,
    get_default_audio_endpoint:
        unsafe extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> HRESULT,
    get_device: usize,
    register_endpoint_notification_callback:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    unregister_endpoint_notification_callback:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IMMDeviceVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    activate: unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> HRESULT,
    open_property_store: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
    get_id: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT,
    get_state: usize,
}

#[repr(C)]
struct IMMDeviceCollectionVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    item: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IAudioEndpointVolumeVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    register_control_change_notify: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    unregister_control_change_notify:
        unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    get_channel_count: usize,
    set_master_volume_level: usize,
    set_master_volume_level_scalar:
        unsafe extern "system" fn(*mut c_void, f32, *const GUID) -> HRESULT,
    get_master_volume_level: usize,
    get_master_volume_level_scalar: unsafe extern "system" fn(*mut c_void, *mut f32) -> HRESULT,
    set_channel_volume_level: usize,
    set_channel_volume_level_scalar: usize,
    get_channel_volume_level: usize,
    get_channel_volume_level_scalar: usize,
    set_mute: unsafe extern "system" fn(*mut c_void, BOOL, *const GUID) -> HRESULT,
    get_mute: unsafe extern "system" fn(*mut c_void, *mut BOOL) -> HRESULT,
    get_volume_step_info: usize,
    volume_step_up: usize,
    volume_step_down: usize,
}

#[repr(C)]
struct IPolicyConfigVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_mix_format: usize,
    get_device_format: usize,
    reset_device_format: usize,
    set_device_format: usize,
    get_processing_period: usize,
    set_processing_period: usize,
    get_share_mode: usize,
    set_share_mode: usize,
    get_property_value: usize,
    set_property_value: usize,
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HRESULT,
    set_endpoint_visibility: usize,
}

#[repr(C)]
struct IPolicyConfigVistaVtbl {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_mix_format: usize,
    get_device_format: usize,
    set_device_format: usize,
    get_processing_period: usize,
    set_processing_period: usize,
    get_share_mode: usize,
    set_share_mode: usize,
    get_property_value: usize,
    set_property_value: usize,
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, *const u16, u32) -> HRESULT,
    set_endpoint_visibility: usize,
}

#[derive(Clone, Debug)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

fn guid_eq(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
}

unsafe fn pwstr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 && len < 2048 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
}

unsafe fn com_release(ptr: *mut c_void) {
    if !ptr.is_null() {
        let vtbl = *(ptr as *mut *const IMMDeviceEnumeratorVtbl);
        ((*vtbl).release)(ptr);
    }
}

unsafe fn create_device_enumerator() -> Option<*mut c_void> {
    let _ = CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
    let mut enum_ptr: *mut c_void = null_mut();
    let hr = CoCreateInstance(
        &CLSID_MM_DEVICE_ENUMERATOR,
        null_mut(),
        CLSCTX_ALL,
        &IID_IMM_DEVICE_ENUMERATOR,
        &mut enum_ptr,
    );
    if hr >= 0 && !enum_ptr.is_null() {
        Some(enum_ptr)
    } else {
        None
    }
}

unsafe fn read_device_id(dev_ptr: *mut c_void) -> Option<String> {
    let vtbl = *(dev_ptr as *mut *const IMMDeviceVtbl);
    let mut id_pwstr: *mut u16 = null_mut();
    let hr = ((*vtbl).get_id)(dev_ptr, &mut id_pwstr);
    if hr < 0 || id_pwstr.is_null() {
        return None;
    }
    let s = pwstr_to_string(id_pwstr);
    CoTaskMemFree(id_pwstr as *const c_void);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

unsafe fn read_device_friendly_name(dev_ptr: *mut c_void) -> String {
    let vtbl = *(dev_ptr as *mut *const IMMDeviceVtbl);
    let mut store_ptr: *mut c_void = null_mut();
    let hr = ((*vtbl).open_property_store)(dev_ptr, STGM_READ, &mut store_ptr);
    if hr < 0 || store_ptr.is_null() {
        return "Loa / Tai nghe".to_string();
    }
    let store_vtbl = *(store_ptr as *mut *const IPropertyStoreVtbl);
    let mut prop: RawPropVariant = zeroed();
    let hr_val = ((*store_vtbl).get_value)(store_ptr, &PKEY_DEVICE_FRIENDLY_NAME, &mut prop);
    let mut name = String::new();
    if hr_val >= 0 && prop.vt == VT_LPWSTR && !prop.ptr_val.is_null() {
        name = pwstr_to_string(prop.ptr_val).trim().to_string();
    }
    let _ = PropVariantClear(&mut prop);
    ((*store_vtbl).release)(store_ptr);
    if name.is_empty() {
        "Loa / Tai nghe".to_string()
    } else {
        name
    }
}

unsafe fn open_default_render_endpoint_and_volume() -> Option<(*mut c_void, *mut c_void, String)> {
    let enumerator = create_device_enumerator()?;
    let enum_vtbl = *(enumerator as *mut *const IMMDeviceEnumeratorVtbl);
    let mut dev_ptr: *mut c_void = null_mut();
    let mut hr =
        ((*enum_vtbl).get_default_audio_endpoint)(enumerator, E_RENDER, E_MULTIMEDIA, &mut dev_ptr);
    if hr < 0 || dev_ptr.is_null() {
        hr = ((*enum_vtbl).get_default_audio_endpoint)(
            enumerator,
            E_RENDER,
            E_CONSOLE,
            &mut dev_ptr,
        );
    }
    com_release(enumerator);
    if hr < 0 || dev_ptr.is_null() {
        return None;
    }

    let friendly_name = read_device_friendly_name(dev_ptr);
    let dev_vtbl = *(dev_ptr as *mut *const IMMDeviceVtbl);
    let mut vol_ptr: *mut c_void = null_mut();
    let hr_act = ((*dev_vtbl).activate)(
        dev_ptr,
        &IID_IAUDIO_ENDPOINT_VOLUME,
        CLSCTX_ALL,
        null_mut(),
        &mut vol_ptr,
    );
    if hr_act < 0 || vol_ptr.is_null() {
        com_release(dev_ptr);
        return None;
    }
    Some((dev_ptr, vol_ptr, friendly_name))
}

unsafe fn read_snapshot_from_volume(vol_ptr: *mut c_void, device_name: String) -> AudioSnapshot {
    let vtbl = *(vol_ptr as *mut *const IAudioEndpointVolumeVtbl);
    let mut level: f32 = 0.0;
    let mut muted: BOOL = 0;
    let _ = ((*vtbl).get_master_volume_level_scalar)(vol_ptr, &mut level);
    let _ = ((*vtbl).get_mute)(vol_ptr, &mut muted);
    let pct = (level.clamp(0.0, 1.0) * 100.0).round() as u8;
    AudioSnapshot {
        volume_pct: pct.min(100),
        muted: muted != 0,
        device_name,
        available: true,
    }
}

pub fn query_audio_snapshot() -> AudioSnapshot {
    unsafe {
        let Some((dev_ptr, vol_ptr, name)) = open_default_render_endpoint_and_volume() else {
            return AudioSnapshot {
                volume_pct: 0,
                muted: true,
                device_name: "Không có thiết bị âm thanh".to_string(),
                available: false,
            };
        };
        let snap = read_snapshot_from_volume(vol_ptr, name);
        com_release(vol_ptr);
        com_release(dev_ptr);
        snap
    }
}

pub fn set_master_volume_pct(pct: u8) -> Option<AudioSnapshot> {
    unsafe {
        let (dev_ptr, vol_ptr, name) = open_default_render_endpoint_and_volume()?;
        let vtbl = *(vol_ptr as *mut *const IAudioEndpointVolumeVtbl);
        let clamped = pct.min(100);
        let scalar = (clamped as f32 / 100.0).clamp(0.0, 1.0);
        let _ = ((*vtbl).set_master_volume_level_scalar)(vol_ptr, scalar, &FLOATDOCK_AUDIO_CTX);
        if clamped > 0 {
            let mut cur_mute: BOOL = 0;
            if ((*vtbl).get_mute)(vol_ptr, &mut cur_mute) >= 0 && cur_mute != 0 {
                let _ = ((*vtbl).set_mute)(vol_ptr, 0, &FLOATDOCK_AUDIO_CTX);
            }
        }
        let snap = read_snapshot_from_volume(vol_ptr, name);
        com_release(vol_ptr);
        com_release(dev_ptr);
        Some(snap)
    }
}

pub fn adjust_master_volume_delta(delta_pct: i32) -> Option<AudioSnapshot> {
    unsafe {
        let (dev_ptr, vol_ptr, name) = open_default_render_endpoint_and_volume()?;
        let vtbl = *(vol_ptr as *mut *const IAudioEndpointVolumeVtbl);
        let mut cur_scalar: f32 = 0.0;
        let _ = ((*vtbl).get_master_volume_level_scalar)(vol_ptr, &mut cur_scalar);
        let cur_pct = (cur_scalar.clamp(0.0, 1.0) * 100.0).round() as i32;
        let next_pct = (cur_pct + delta_pct).clamp(0, 100) as u8;
        let next_scalar = (next_pct as f32 / 100.0).clamp(0.0, 1.0);
        let _ =
            ((*vtbl).set_master_volume_level_scalar)(vol_ptr, next_scalar, &FLOATDOCK_AUDIO_CTX);
        if delta_pct > 0 && next_pct > 0 {
            let mut cur_mute: BOOL = 0;
            if ((*vtbl).get_mute)(vol_ptr, &mut cur_mute) >= 0 && cur_mute != 0 {
                let _ = ((*vtbl).set_mute)(vol_ptr, 0, &FLOATDOCK_AUDIO_CTX);
            }
        }
        let snap = read_snapshot_from_volume(vol_ptr, name);
        com_release(vol_ptr);
        com_release(dev_ptr);
        Some(snap)
    }
}

pub fn toggle_master_mute() -> Option<AudioSnapshot> {
    unsafe {
        let (dev_ptr, vol_ptr, name) = open_default_render_endpoint_and_volume()?;
        let vtbl = *(vol_ptr as *mut *const IAudioEndpointVolumeVtbl);
        let mut cur_mute: BOOL = 0;
        let _ = ((*vtbl).get_mute)(vol_ptr, &mut cur_mute);
        let next_mute: BOOL = if cur_mute != 0 { 0 } else { 1 };
        let _ = ((*vtbl).set_mute)(vol_ptr, next_mute, &FLOATDOCK_AUDIO_CTX);
        let snap = read_snapshot_from_volume(vol_ptr, name);
        com_release(vol_ptr);
        com_release(dev_ptr);
        Some(snap)
    }
}

pub fn enumerate_audio_output_devices() -> Vec<AudioOutputDevice> {
    let mut devices = Vec::new();
    unsafe {
        let Some(enumerator) = create_device_enumerator() else {
            return devices;
        };
        let enum_vtbl = *(enumerator as *mut *const IMMDeviceEnumeratorVtbl);

        let mut default_id = String::new();
        let mut def_dev: *mut c_void = null_mut();
        if ((*enum_vtbl).get_default_audio_endpoint)(
            enumerator,
            E_RENDER,
            E_MULTIMEDIA,
            &mut def_dev,
        ) >= 0
            && !def_dev.is_null()
        {
            default_id = read_device_id(def_dev).unwrap_or_default();
            com_release(def_dev);
        }

        let mut coll_ptr: *mut c_void = null_mut();
        let hr = ((*enum_vtbl).enum_audio_endpoints)(
            enumerator,
            E_RENDER,
            DEVICE_STATE_ACTIVE,
            &mut coll_ptr,
        );
        if hr >= 0 && !coll_ptr.is_null() {
            let coll_vtbl = *(coll_ptr as *mut *const IMMDeviceCollectionVtbl);
            let mut count: u32 = 0;
            if ((*coll_vtbl).get_count)(coll_ptr, &mut count) >= 0 {
                for idx in 0..count.min(16) {
                    let mut item_ptr: *mut c_void = null_mut();
                    if ((*coll_vtbl).item)(coll_ptr, idx, &mut item_ptr) >= 0 && !item_ptr.is_null()
                    {
                        if let Some(id) = read_device_id(item_ptr) {
                            let name = read_device_friendly_name(item_ptr);
                            let is_default = !default_id.is_empty() && id == default_id;
                            devices.push(AudioOutputDevice {
                                id,
                                name,
                                is_default,
                            });
                        }
                        com_release(item_ptr);
                    }
                }
            }
            com_release(coll_ptr);
        }
        com_release(enumerator);
    }
    devices
}

pub fn set_default_audio_output_device(device_id: &str) -> bool {
    if device_id.trim().is_empty() {
        return false;
    }
    unsafe {
        let _ = CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
        let wide_id = to_wide(device_id);

        let mut policy_ptr: *mut c_void = null_mut();
        let hr = CoCreateInstance(
            &CLSID_POLICY_CONFIG_CLIENT,
            null_mut(),
            CLSCTX_ALL,
            &IID_IPOLICY_CONFIG,
            &mut policy_ptr,
        );
        if hr >= 0 && !policy_ptr.is_null() {
            let vtbl = *(policy_ptr as *mut *const IPolicyConfigVtbl);
            let r0 = ((*vtbl).set_default_endpoint)(policy_ptr, wide_id.as_ptr(), E_CONSOLE);
            let r1 = ((*vtbl).set_default_endpoint)(policy_ptr, wide_id.as_ptr(), E_MULTIMEDIA);
            let _ = ((*vtbl).set_default_endpoint)(policy_ptr, wide_id.as_ptr(), E_COMMUNICATIONS);
            ((*vtbl).release)(policy_ptr);
            return r0 >= 0 || r1 >= 0;
        }

        // Vista / fallback IPolicyConfig interface
        let mut vista_ptr: *mut c_void = null_mut();
        let hr_v = CoCreateInstance(
            &CLSID_POLICY_CONFIG_CLIENT,
            null_mut(),
            CLSCTX_ALL,
            &IID_IPOLICY_CONFIG_VISTA,
            &mut vista_ptr,
        );
        if hr_v >= 0 && !vista_ptr.is_null() {
            let vtbl = *(vista_ptr as *mut *const IPolicyConfigVistaVtbl);
            let r0 = ((*vtbl).set_default_endpoint)(vista_ptr, wide_id.as_ptr(), E_CONSOLE);
            let r1 = ((*vtbl).set_default_endpoint)(vista_ptr, wide_id.as_ptr(), E_MULTIMEDIA);
            let _ = ((*vtbl).set_default_endpoint)(vista_ptr, wide_id.as_ptr(), E_COMMUNICATIONS);
            ((*vtbl).release)(vista_ptr);
            return r0 >= 0 || r1 >= 0;
        }
        false
    }
}

fn is_windows_11_or_newer() -> bool {
    unsafe {
        let mut info: RawOsVersionInfoW = zeroed();
        info.dw_os_version_info_size = size_of::<RawOsVersionInfoW>() as u32;
        if RtlGetVersion(&mut info) == 0 {
            info.dw_major_version > 10
                || (info.dw_major_version == 10 && info.dw_build_number >= 22000)
        } else {
            true
        }
    }
}

fn send_single_vk(vk: u16) {
    unsafe {
        let kb = |flags: u32| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [kb(0), kb(KEYEVENTF_KEYUP)];
        SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
    }
}

pub fn open_volume_flyout() {
    if is_windows_11_or_newer() {
        // Windows 11 native Sound Output & Volume Quick Settings flyout (Win + Ctrl + V)
        unsafe {
            let kb = |vk: u16, flags: u32| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            let inputs = [
                kb(VK_LWIN, 0),
                kb(VK_LCONTROL, 0),
                kb(0x56, 0), // 'V'
                kb(0x56, KEYEVENTF_KEYUP),
                kb(VK_LCONTROL, KEYEVENTF_KEYUP),
                kb(VK_LWIN, KEYEVENTF_KEYUP),
            ];
            SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
        }
    } else {
        // Windows 10 compact volume flyout slider
        launch_app("SndVol.exe", Some("-f"));
    }
}

pub fn open_volume_mixer() {
    if is_windows_11_or_newer() {
        launch_app("ms-settings:apps-volume", None);
    } else {
        launch_app("SndVol.exe", None);
    }
}

pub fn media_play_pause() {
    send_single_vk(VK_MEDIA_PLAY_PAUSE);
}

pub fn media_next_track() {
    send_single_vk(VK_MEDIA_NEXT_TRACK);
}

pub fn media_prev_track() {
    send_single_vk(VK_MEDIA_PREV_TRACK);
}

// =========================================================================================
// Event-driven Core Audio COM Notification Callbacks (0.00% CPU when idle!)
// =========================================================================================

#[repr(C)]
struct IAudioEndpointVolumeCallbackVtbl {
    query_interface:
        unsafe extern "system" fn(*mut VolumeComCallback, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut VolumeComCallback) -> u32,
    release: unsafe extern "system" fn(*mut VolumeComCallback) -> u32,
    on_notify: unsafe extern "system" fn(*mut VolumeComCallback, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct VolumeComCallback {
    vtbl: *const IAudioEndpointVolumeCallbackVtbl,
    refs: AtomicU32,
    target_hwnd: AtomicIsize,
}

static VOLUME_CB_VTBL: IAudioEndpointVolumeCallbackVtbl = IAudioEndpointVolumeCallbackVtbl {
    query_interface: vol_cb_qi,
    add_ref: vol_cb_add_ref,
    release: vol_cb_release,
    on_notify: vol_cb_on_notify,
};

unsafe extern "system" fn vol_cb_qi(
    this: *mut VolumeComCallback,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    if !riid.is_null()
        && (guid_eq(&*riid, &IID_IUNKNOWN)
            || guid_eq(&*riid, &IID_IAUDIO_ENDPOINT_VOLUME_CALLBACK))
    {
        *ppv = this as *mut c_void;
        vol_cb_add_ref(this);
        S_OK
    } else {
        *ppv = null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn vol_cb_add_ref(this: *mut VolumeComCallback) -> u32 {
    (*this).refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn vol_cb_release(this: *mut VolumeComCallback) -> u32 {
    let prev = (*this).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this));
        0
    } else {
        prev - 1
    }
}

unsafe extern "system" fn vol_cb_on_notify(
    this: *mut VolumeComCallback,
    _notify_data: *mut c_void,
) -> HRESULT {
    let hwnd = (*this).target_hwnd.load(Ordering::Relaxed) as HWND;
    if !hwnd.is_null() {
        PostMessageW(hwnd, WM_APP_AUDIO_CHANGED, 0 as WPARAM, 0 as LPARAM);
    }
    S_OK
}

#[repr(C)]
struct IMMNotificationClientVtblRaw {
    query_interface:
        unsafe extern "system" fn(*mut DeviceComCallback, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut DeviceComCallback) -> u32,
    release: unsafe extern "system" fn(*mut DeviceComCallback) -> u32,
    on_device_state_changed:
        unsafe extern "system" fn(*mut DeviceComCallback, *const u16, u32) -> HRESULT,
    on_device_added: unsafe extern "system" fn(*mut DeviceComCallback, *const u16) -> HRESULT,
    on_device_removed: unsafe extern "system" fn(*mut DeviceComCallback, *const u16) -> HRESULT,
    on_default_device_changed:
        unsafe extern "system" fn(*mut DeviceComCallback, u32, u32, *const u16) -> HRESULT,
    on_property_value_changed:
        unsafe extern "system" fn(*mut DeviceComCallback, *const u16, PropertyKey) -> HRESULT,
}

#[repr(C)]
struct DeviceComCallback {
    vtbl: *const IMMNotificationClientVtblRaw,
    refs: AtomicU32,
    target_hwnd: AtomicIsize,
}

static DEVICE_CB_VTBL: IMMNotificationClientVtblRaw = IMMNotificationClientVtblRaw {
    query_interface: dev_cb_qi,
    add_ref: dev_cb_add_ref,
    release: dev_cb_release,
    on_device_state_changed: dev_cb_state_changed,
    on_device_added: dev_cb_added,
    on_device_removed: dev_cb_removed,
    on_default_device_changed: dev_cb_default_changed,
    on_property_value_changed: dev_cb_prop_changed,
};

unsafe extern "system" fn dev_cb_qi(
    this: *mut DeviceComCallback,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    if !riid.is_null()
        && (guid_eq(&*riid, &IID_IUNKNOWN) || guid_eq(&*riid, &IID_IMM_NOTIFICATION_CLIENT))
    {
        *ppv = this as *mut c_void;
        dev_cb_add_ref(this);
        S_OK
    } else {
        *ppv = null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn dev_cb_add_ref(this: *mut DeviceComCallback) -> u32 {
    (*this).refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn dev_cb_release(this: *mut DeviceComCallback) -> u32 {
    let prev = (*this).refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this));
        0
    } else {
        prev - 1
    }
}

unsafe fn post_device_topology_changed(this: *mut DeviceComCallback) {
    let hwnd = (*this).target_hwnd.load(Ordering::Relaxed) as HWND;
    if !hwnd.is_null() {
        // wparam = 1 signals default endpoint or device list changed -> rebind endpoint volume callback
        PostMessageW(hwnd, WM_APP_AUDIO_CHANGED, 1 as WPARAM, 0 as LPARAM);
    }
}

unsafe extern "system" fn dev_cb_state_changed(
    this: *mut DeviceComCallback,
    _device_id: *const u16,
    _new_state: u32,
) -> HRESULT {
    post_device_topology_changed(this);
    S_OK
}

unsafe extern "system" fn dev_cb_added(
    this: *mut DeviceComCallback,
    _device_id: *const u16,
) -> HRESULT {
    post_device_topology_changed(this);
    S_OK
}

unsafe extern "system" fn dev_cb_removed(
    this: *mut DeviceComCallback,
    _device_id: *const u16,
) -> HRESULT {
    post_device_topology_changed(this);
    S_OK
}

unsafe extern "system" fn dev_cb_default_changed(
    this: *mut DeviceComCallback,
    flow: u32,
    _role: u32,
    _device_id: *const u16,
) -> HRESULT {
    if flow == E_RENDER {
        post_device_topology_changed(this);
    }
    S_OK
}

unsafe extern "system" fn dev_cb_prop_changed(
    _this: *mut DeviceComCallback,
    _device_id: *const u16,
    _key: PropertyKey,
) -> HRESULT {
    S_OK
}

pub struct AudioEndpointWatcher {
    enumerator: *mut c_void,
    endpoint_volume: *mut c_void,
    dev_cb: *mut DeviceComCallback,
    vol_cb: *mut VolumeComCallback,
    dev_registered: bool,
    vol_registered: bool,
}

impl AudioEndpointWatcher {
    pub fn install(target_hwnd: HWND) -> Self {
        unsafe {
            let dev_cb = Box::into_raw(Box::new(DeviceComCallback {
                vtbl: &DEVICE_CB_VTBL,
                refs: AtomicU32::new(1),
                target_hwnd: AtomicIsize::new(target_hwnd as isize),
            }));
            let vol_cb = Box::into_raw(Box::new(VolumeComCallback {
                vtbl: &VOLUME_CB_VTBL,
                refs: AtomicU32::new(1),
                target_hwnd: AtomicIsize::new(target_hwnd as isize),
            }));

            let enumerator = create_device_enumerator().unwrap_or(null_mut());
            let mut dev_registered = false;
            if !enumerator.is_null() {
                let enum_vtbl = *(enumerator as *mut *const IMMDeviceEnumeratorVtbl);
                if ((*enum_vtbl).register_endpoint_notification_callback)(
                    enumerator,
                    dev_cb as *mut c_void,
                ) >= 0
                {
                    dev_registered = true;
                }
            }

            let mut watcher = Self {
                enumerator,
                endpoint_volume: null_mut(),
                dev_cb,
                vol_cb,
                dev_registered,
                vol_registered: false,
            };
            watcher.rebind_default_endpoint();
            watcher
        }
    }

    pub fn rebind_default_endpoint(&mut self) {
        unsafe {
            if !self.endpoint_volume.is_null() {
                if self.vol_registered {
                    let vtbl = *(self.endpoint_volume as *mut *const IAudioEndpointVolumeVtbl);
                    let _ = ((*vtbl).unregister_control_change_notify)(
                        self.endpoint_volume,
                        self.vol_cb as *mut c_void,
                    );
                    self.vol_registered = false;
                }
                com_release(self.endpoint_volume);
                self.endpoint_volume = null_mut();
            }

            if let Some((dev_ptr, vol_ptr, _)) = open_default_render_endpoint_and_volume() {
                com_release(dev_ptr);
                let vtbl = *(vol_ptr as *mut *const IAudioEndpointVolumeVtbl);
                if ((*vtbl).register_control_change_notify)(vol_ptr, self.vol_cb as *mut c_void)
                    >= 0
                {
                    self.vol_registered = true;
                }
                self.endpoint_volume = vol_ptr;
            }
        }
    }
}

impl Drop for AudioEndpointWatcher {
    fn drop(&mut self) {
        unsafe {
            if !self.vol_cb.is_null() {
                (*self.vol_cb).target_hwnd.store(0, Ordering::SeqCst);
            }
            if !self.dev_cb.is_null() {
                (*self.dev_cb).target_hwnd.store(0, Ordering::SeqCst);
            }

            if !self.endpoint_volume.is_null() {
                if self.vol_registered {
                    let vtbl = *(self.endpoint_volume as *mut *const IAudioEndpointVolumeVtbl);
                    let _ = ((*vtbl).unregister_control_change_notify)(
                        self.endpoint_volume,
                        self.vol_cb as *mut c_void,
                    );
                }
                com_release(self.endpoint_volume);
                self.endpoint_volume = null_mut();
            }

            if !self.enumerator.is_null() {
                if self.dev_registered {
                    let enum_vtbl = *(self.enumerator as *mut *const IMMDeviceEnumeratorVtbl);
                    let _ = ((*enum_vtbl).unregister_endpoint_notification_callback)(
                        self.enumerator,
                        self.dev_cb as *mut c_void,
                    );
                }
                com_release(self.enumerator);
                self.enumerator = null_mut();
            }

            if !self.vol_cb.is_null() {
                vol_cb_release(self.vol_cb);
                self.vol_cb = null_mut();
            }
            if !self.dev_cb.is_null() {
                dev_cb_release(self.dev_cb);
                self.dev_cb = null_mut();
            }
        }
    }
}
