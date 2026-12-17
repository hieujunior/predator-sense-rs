//! Windows `ROOT\WMI` -> `AcerGamingFunction` WMI client and `gmInput` / `gmOutput`
//! `SAFEARRAY(VT_UI1)` (`cim_type = 8209` / `0x2011`) + scalar packing (`re-services-hardware.md`).

use crate::ServiceError;

/// `CIM_FLAG_ARRAY | CIM_UINT8` (`0x2011 = 8209`).
pub const CIM_UINT8_ARRAY: i32 = 8209;

/// `AcerGamingFunction` WMI method names verified in `AcerHardwareService.exe`.
pub mod methods {
    pub const SET_GAMING_PROFILE: &str = "SetGamingProfile";
    pub const GET_GAMING_PROFILE: &str = "GetGamingProfile";
    pub const GET_GAMING_SYS_INFO: &str = "GetGamingSysInfo";
    pub const SET_GAMING_FAN_BEHAVIOR: &str = "SetGamingFanBehavior";
    pub const GET_GAMING_FAN_BEHAVIOR: &str = "GetGamingFanBehavior";
    pub const SET_GAMING_FAN_SPEED: &str = "SetGamingFanSpeed";
    pub const GET_GAMING_FAN_SPEED: &str = "GetGamingFanSpeed";
    pub const SET_GAMING_FAN_TABLE: &str = "SetGamingFanTable";
    pub const GET_GAMING_FAN_TABLE: &str = "GetGamingFanTable";
    pub const SET_GAMING_MISC_SETTING: &str = "SetGamingMiscSetting";
    pub const GET_GAMING_MISC_SETTING: &str = "GetGamingMiscSetting";
    pub const SET_GAMING_LED: &str = "SetGamingLED";
    pub const GET_GAMING_LED: &str = "GetGamingLED";
    pub const SET_GAMING_RGB_KB: &str = "SetGamingRgbKb";
    pub const SET_GAMING_KB_BACKLIGHT: &str = "SetGamingKBBacklight";
    pub const GET_GAMING_KB_BACKLIGHT: &str = "GetGamingKBBacklight";
}

/// Fan IDs for `SetGamingFanSpeed` / `GetGamingFanSpeed` (`#40`).
pub const FAN_ID_CPU: u8 = 1;
pub const FAN_ID_GPU1: u8 = 4;

/// `SetGamingFanBehavior` bitmasks for CPU (`0x01`) + GPU1 (`0x08`) = `0x09` (`#40`).
pub const FAN_BEHAVIOR_AUTO_CPU_GPU1: u64 = 0x0041_0009;
pub const FAN_BEHAVIOR_MANUAL_CPU_GPU1: u64 = 0x00C3_0009;

/// Sub-command `0x0B` bit-packing observed in `AcerHardwareService.exe` (`0x14000d8e4`–`0x14000d92e`):
/// `gmInput = ((value as u64) << 8) | 0x0B`.
pub fn pack_misc_setting(value: u32) -> u64 {
    ((value as u64) << 8) | 0x0B
}

/// Packs `SetGamingProfile` `gmInput` (`byte 0 = 0x02`, `byte 3 = mode`, `#40`).
pub fn pack_gaming_profile(mode: u8) -> u64 {
    ((mode as u64) << 24) | 0x02
}

/// Packs `SetGamingMiscSetting` for `MUX Switch` (`sub_cmd = 0x02`, `1` = Automatic Select,
/// `2` = Optimus, `3` = Discrete GPU Only, `#47`/`#48`).
pub fn pack_mux_setting(discrete_only: bool) -> u64 {
    let val = if discrete_only { 3u64 } else { 2u64 };
    (val << 8) | 0x02
}

/// Packs `SetGamingMiscSetting` for 3-way `GpuMuxMode` (`sub_cmd = 0x02`).
pub fn pack_mux_mode(mode: predator_core::GpuMuxMode) -> u64 {
    ((mode as u64) << 8) | 0x02
}

/// Packs `SetGamingMiscSetting` for `BOOT_SOUND` (`sub_cmd = 0x06`, `1` = enabled, `0` = disabled, `#57`).
pub fn pack_boot_sound(enabled: bool) -> u64 {
    let val = if enabled { 1u64 } else { 0u64 };
    (val << 8) | 0x06
}

/// Packs `SetGamingProfile` for `LCD Overdrive` (`byte 0 = 0x10`, `byte 6 = 0|1`, `#47`/`#48`).
pub fn pack_lcd_overdrive(enabled: bool) -> u64 {
    if enabled {
        0x0001_0000_0000_0010
    } else {
        0x0000_0000_0000_0010
    }
}

/// Packs `SetGamingFanBehavior` `gmInput` (fan group mask + mode).
pub fn pack_fan_behavior(fan_group_mask: u8, mode: u8) -> u64 {
    ((mode as u64) << 8) | (fan_group_mask as u64)
}

/// Packs `SetGamingFanSpeed` `gmInput` (`fan_id`: `1` = CPU, `4` = GPU1; `duty_percent`: `0..=100`).
pub fn pack_fan_speed(fan_id: u8, duty_percent: u8) -> u64 {
    let clamped = duty_percent.min(100);
    ((clamped as u64) << 8) | (fan_id as u64)
}

/// Packs `SetGamingRgbKb` `gmInput` (`u64`: `byte 0 = zone_mask`, `byte 1 = R`, `byte 2 = G`, `byte 3 = B`).
pub fn pack_rgb_kb_zone(zone_mask: u8, r: u8, g: u8, b: u8) -> u64 {
    (zone_mask as u64) | ((r as u64) << 8) | ((g as u64) << 16) | ((b as u64) << 24)
}

/// Builds the 12-byte `SetGamingLED` enable payload (`buf[0] = 0x08`, `buf[5] = 0x0F`, `#42`).
pub fn pack_gaming_led_enable_12() -> [u8; 12] {
    let mut buf = [0u8; 12];
    buf[0] = 0x08;
    buf[5] = 0x0F;
    buf
}

/// Builds the 8-byte fallback `SetGamingLED` enable payload (`buf[0] = 0x08`, `buf[5] = 0x0F`, `#42`).
pub fn pack_gaming_led_enable_8() -> [u8; 8] {
    let mut buf = [0u8; 8];
    buf[0] = 0x08;
    buf[5] = 0x0F;
    buf
}

/// Builds the 16-byte `SetGamingKBBacklight` payload (`#40`):
/// `buf[0]=mode, buf[1]=speed, buf[2]=brightness, buf[3]=0, buf[4]=direction, buf[5..8]=RGB, buf[8]=0x03, buf[9]=0x01`.
pub fn pack_kb_backlight_16(
    mode: u8,
    speed: u8,
    brightness: u8,
    direction: u8,
    r: u8,
    g: u8,
    b: u8,
) -> [u8; 16] {
    [
        mode,
        speed,
        brightness.min(100),
        0x00,
        direction,
        r,
        g,
        b,
        0x03,
        0x01,
        0,
        0,
        0,
        0,
        0,
        0,
    ]
}

/// Hardware events emitted by `ROOT\WMI` `APGeEvent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApgeHardwareEvent {
    TurboKey,
    PredatorSenseKey,
    AcStatus(bool),
    BatteryBoost(bool),
}

/// Decodes `APGeEvent.EventDetail` (`uint8[]`) into a typed `ApgeHardwareEvent`.
pub fn decode_apge_event_detail(detail: &[u8]) -> Option<ApgeHardwareEvent> {
    let b0 = *detail.first()?;
    let b1 = *detail.get(1).unwrap_or(&0);
    match b0 {
        0x07 if b1 == 4 || b1 == 5 => Some(ApgeHardwareEvent::TurboKey),
        0x07 => Some(ApgeHardwareEvent::PredatorSenseKey),
        0x08 => Some(ApgeHardwareEvent::AcStatus(b1 != 0)),
        0x09 => Some(ApgeHardwareEvent::BatteryBoost(b1 != 0)),
        _ => None,
    }
}

/// Returns the expected `SAFEARRAY(VT_UI1)` byte payload for `method_name`
/// (`re-services-hardware.md` / `#23` / `#35`):
/// - `Get*` methods -> 4 bytes (`u32` LE)
/// - `SetGamingKBBacklight` -> 16 bytes (`buf[2] = brightness_0_to_100`, `buf[7] = 0x00`, `buf[8] = 0x03`, `buf[9] = 0x01`)
/// - `Set*` methods -> 8 bytes (`u64` LE)
pub fn pack_input_bytes(method_name: &str, gm_input: u64) -> Vec<u8> {
    if method_name.starts_with("Get") {
        (gm_input as u32).to_le_bytes().to_vec()
    } else if method_name == methods::SET_GAMING_KB_BACKLIGHT {
        let mut buf = vec![0u8; 16];
        buf[2] = gm_input.min(100) as u8;
        buf[7] = 0x00;
        buf[8] = 0x03;
        buf[9] = 0x01;
        buf
    } else {
        gm_input.to_le_bytes().to_vec()
    }
}

/// Decodes up to 8 little-endian bytes from a `SAFEARRAY(VT_UI1)` `gmOutput` into a `u64`.
pub fn unpack_output_bytes(bytes: &[u8]) -> u64 {
    let mut buf = [0u8; 8];
    let n = bytes.len().min(8);
    buf[..n].copy_from_slice(&bytes[..n]);
    u64::from_le_bytes(buf)
}

/// Executes an `AcerGamingFunction` WMI method and returns the raw `gmOutput` bytes
/// (e.g. 15-byte `GetGamingKBBacklight(1)` response).
#[cfg(windows)]
pub fn exec_acer_gaming_method_vec(
    method_name: &str,
    gm_input: u64,
) -> Result<Vec<u8>, ServiceError> {
    let (_, raw) = exec_acer_gaming_impl(method_name, gm_input, None)?;
    Ok(raw)
}

/// Executes an `AcerGamingFunction` WMI method with an explicit byte slice when `cim_type == 8209`.
#[cfg(windows)]
pub fn exec_acer_gaming_method_bytes(method_name: &str, bytes: &[u8]) -> Result<u64, ServiceError> {
    let (val, _) = exec_acer_gaming_impl(method_name, 0, Some(bytes))?;
    Ok(val)
}

/// Executes an `AcerGamingFunction` WMI method on `ROOT\WMI` and returns `gmOutput` as `u64`.
/// Handles both `cim_type == 8209` (`0x2011` `SAFEARRAY(VT_UI1)`) and scalar `VT_UI8`/`VT_UI4`.
#[cfg(windows)]
pub fn exec_acer_gaming_method(method_name: &str, gm_input: u64) -> Result<u64, ServiceError> {
    let (val, _) = exec_acer_gaming_impl(method_name, gm_input, None)?;
    Ok(val)
}

#[cfg(windows)]
fn exec_acer_gaming_impl(
    method_name: &str,
    gm_input: u64,
    explicit_bytes: Option<&[u8]>,
) -> Result<(u64, Vec<u8>), ServiceError> {
    use std::ffi::c_void;
    use windows::core::{BSTR, VARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Ole::{
        SafeArrayAccessData, SafeArrayCreateVector, SafeArrayGetLBound, SafeArrayGetUBound,
        SafeArrayUnaccessData,
    };
    use windows::Win32::System::Variant::{
        VT_ARRAY, VT_BSTR, VT_I4, VT_UI1, VT_UI4, VT_UI8,
    };
    use windows::Win32::System::Wmi::{
        IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
    };

    const RPC_C_AUTHN_WINNT: u32 = 10;
    const RPC_C_AUTHZ_NONE: u32 = 0;

    unsafe fn bytes_to_safearray_variant(bytes: &[u8]) -> Result<VARIANT, ServiceError> {
        let psa = SafeArrayCreateVector(VT_UI1, 0, bytes.len() as u32);
        if psa.is_null() {
            return Err(ServiceError::Hardware(
                "SafeArrayCreateVector(VT_UI1) returned null".to_string(),
            ));
        }
        let mut data_ptr: *mut c_void = std::ptr::null_mut();
        SafeArrayAccessData(psa, &mut data_ptr)
            .map_err(|e| ServiceError::Hardware(format!("SafeArrayAccessData failed: {e}")))?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data_ptr.cast::<u8>(), bytes.len());
        SafeArrayUnaccessData(psa)
            .map_err(|e| ServiceError::Hardware(format!("SafeArrayUnaccessData failed: {e}")))?;

        let var = VARIANT::default();
        let mut raw = *var.as_raw();
        raw.Anonymous.Anonymous.vt = (VT_ARRAY | VT_UI1).0;
        raw.Anonymous.Anonymous.Anonymous.parray = psa.cast();
        std::mem::forget(var);
        Ok(VARIANT::from_raw(raw))
    }

    unsafe fn decode_gm_output_variant(var: &VARIANT) -> Result<(u64, Vec<u8>), ServiceError> {
        let raw = &var.as_raw().Anonymous.Anonymous;
        let vt = raw.vt;

        if vt == (VT_ARRAY | VT_UI1).0 {
            let psa = raw
                .Anonymous
                .parray
                .cast::<windows::Win32::System::Com::SAFEARRAY>();
            if psa.is_null() {
                return Ok((0, Vec::new()));
            }
            let lbound = SafeArrayGetLBound(psa, 1)
                .map_err(|e| ServiceError::Hardware(format!("SafeArrayGetLBound failed: {e}")))?;
            let ubound = SafeArrayGetUBound(psa, 1)
                .map_err(|e| ServiceError::Hardware(format!("SafeArrayGetUBound failed: {e}")))?;
            if ubound < lbound {
                return Ok((0, Vec::new()));
            }
            let len = (ubound - lbound + 1) as usize;
            let mut data_ptr: *mut c_void = std::ptr::null_mut();
            SafeArrayAccessData(psa, &mut data_ptr).map_err(|e| {
                ServiceError::Hardware(format!("SafeArrayAccessData(out) failed: {e}"))
            })?;
            let slice = std::slice::from_raw_parts(data_ptr.cast::<u8>(), len);
            let vec_bytes = slice.to_vec();
            let val = unpack_output_bytes(slice);
            let _ = SafeArrayUnaccessData(psa);
            return Ok((val, vec_bytes));
        }

        if vt == VT_UI8.0 {
            let v = raw.Anonymous.ullVal;
            return Ok((v, v.to_le_bytes().to_vec()));
        }
        if vt == VT_UI4.0 {
            let v = raw.Anonymous.ulVal as u64;
            return Ok((v, (v as u32).to_le_bytes().to_vec()));
        }
        if vt == VT_I4.0 {
            let v = raw.Anonymous.lVal as u64;
            return Ok((v, (v as u32).to_le_bytes().to_vec()));
        }
        if vt == VT_BSTR.0 {
            if let Ok(bstr) = BSTR::try_from(var) {
                if let Ok(parsed) = bstr.to_string().trim().parse::<u64>() {
                    return Ok((parsed, parsed.to_le_bytes().to_vec()));
                }
            }
        }
        let v = u64::try_from(var).unwrap_or(0);
        Ok((v, v.to_le_bytes().to_vec()))
    }

    unsafe {
        let hr_init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr_init.is_ok();

        let result = (|| -> Result<(u64, Vec<u8>), ServiceError> {
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| ServiceError::Hardware(format!("WbemLocator failed: {e}")))?;

            let namespace = BSTR::from("ROOT\\WMI");
            let services: IWbemServices = locator
                .ConnectServer(
                    &namespace,
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ConnectServer ROOT\\WMI failed: {e}")))?;

            CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .map_err(|e| ServiceError::Hardware(format!("CoSetProxyBlanket failed: {e}")))?;

            let enumerator = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM AcerGamingFunction"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ExecQuery AcerGamingFunction failed: {e}")))?;

            let mut objs = [None; 1];
            let mut returned = 0u32;
            enumerator
                .Next(WBEM_INFINITE, &mut objs, &mut returned)
                .ok()
                .map_err(|e| ServiceError::Hardware(format!("WMI Next failed: {e}")))?;

            let instance = objs[0]
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("AcerGamingFunction instance not found".to_string()))?;

            let mut path_var = VARIANT::default();
            instance
                .Get(&BSTR::from("__PATH"), 0, &mut path_var, None, None)
                .map_err(|e| ServiceError::Hardware(format!("Get __PATH failed: {e}")))?;
            let obj_path = BSTR::try_from(&path_var)
                .map_err(|e| ServiceError::Hardware(format!("__PATH not BSTR: {e}")))?;

            let mut class_def_opt = None;
            services
                .GetObject(
                    &BSTR::from("AcerGamingFunction"),
                    Default::default(),
                    None,
                    Some(&mut class_def_opt),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("GetObject AcerGamingFunction failed: {e}")))?;
            let class_def = class_def_opt
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("AcerGamingFunction class object was null".to_string()))?;

            let mut in_params_def = None;
            class_def
                .GetMethod(&BSTR::from(method_name), 0, &mut in_params_def, std::ptr::null_mut())
                .map_err(|e| ServiceError::Hardware(format!("GetMethod {method_name} failed: {e}")))?;

            let in_params = in_params_def
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware(format!("missing in_params for {method_name}")))?
                .SpawnInstance(0)
                .map_err(|e| ServiceError::Hardware(format!("SpawnInstance failed: {e}")))?;

            let mut existing_var = VARIANT::default();
            let mut cim_type: i32 = 0;
            in_params
                .Get(&BSTR::from("gmInput"), 0, &mut existing_var, Some(&mut cim_type), None)
                .map_err(|e| ServiceError::Hardware(format!("Inspect gmInput failed: {e}")))?;

            let put_res = if cim_type == CIM_UINT8_ARRAY {
                let owned;
                let bytes = match explicit_bytes {
                    Some(b) => b,
                    None => {
                        owned = pack_input_bytes(method_name, gm_input);
                        &owned
                    }
                };
                let input_var = bytes_to_safearray_variant(bytes)?;
                in_params.Put(&BSTR::from("gmInput"), 0, &input_var, 0)
            } else if cim_type == 3 || cim_type == 19 {
                let primary = VARIANT::from(gm_input as i32);
                match in_params.Put(&BSTR::from("gmInput"), 0, &primary, 0) {
                    Ok(()) => Ok(()),
                    Err(_) => {
                        let fallback = VARIANT::from(gm_input as u32);
                        in_params.Put(&BSTR::from("gmInput"), 0, &fallback, 0)
                    }
                }
            } else {
                // CIM_UINT64 (21) / CIM_SINT64 (20): WMI COM Put expects VT_BSTR, fallback VT_UI8
                let primary = VARIANT::from(BSTR::from(gm_input.to_string()));
                match in_params.Put(&BSTR::from("gmInput"), 0, &primary, 0) {
                    Ok(()) => Ok(()),
                    Err(_) => {
                        let fallback = VARIANT::from(gm_input);
                        in_params.Put(&BSTR::from("gmInput"), 0, &fallback, 0)
                    }
                }
            };

            put_res.map_err(|e| {
                ServiceError::Hardware(format!(
                    "Put gmInput failed ({method_name}, cim_type={cim_type}): {e}"
                ))
            })?;

            let mut out_params = None;
            services
                .ExecMethod(
                    &obj_path,
                    &BSTR::from(method_name),
                    Default::default(),
                    None,
                    &in_params,
                    Some(&mut out_params),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ExecMethod {method_name} failed: {e}")))?;

            if method_name == methods::SET_GAMING_MISC_SETTING
                || method_name == methods::SET_GAMING_RGB_KB
            {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }

            let mut output_val = 0u64;
            let mut output_vec = Vec::new();
            if let Some(out) = out_params {
                let mut out_var = VARIANT::default();
                if out.Get(&BSTR::from("gmOutput"), 0, &mut out_var, None, None).is_ok() {
                    let (v, raw_vec) = decode_gm_output_variant(&out_var)?;
                    output_val = v;
                    output_vec = raw_vec;
                }
            }
            if method_name.starts_with("Set") && (output_val & 0xFF) != 0 {
                return Err(ServiceError::Hardware(format!(
                    "{method_name} returned error status: gmOutput=0x{output_val:X}"
                )));
            }
            Ok((output_val, output_vec))
        })();

        if should_uninit {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
pub fn exec_acer_gaming_method(_method_name: &str, _gm_input: u64) -> Result<u64, ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

#[cfg(not(windows))]
pub fn exec_acer_gaming_method_bytes(
    _method_name: &str,
    _bytes: &[u8],
) -> Result<u64, ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

#[cfg(not(windows))]
pub fn exec_acer_gaming_method_vec(
    _method_name: &str,
    _gm_input: u64,
) -> Result<Vec<u8>, ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

/// Queries `ROOT\WMI` `MSAcpi_ThermalZoneTemperature` and returns Celsius `(raw - 2732) / 10.0`.
#[cfg(windows)]
pub fn read_acpi_thermal_zone_c() -> Option<f32> {
    use windows::core::{BSTR, VARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Wmi::{
        IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
    };

    unsafe {
        let hr_init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr_init.is_ok();
        let temp = (|| -> Option<f32> {
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            // 1. Prefer `ROOT\CIMV2` `Win32_PerfFormattedData_Counters_ThermalZoneInformation` (`\_TZ.TZ01`),
            //    because `TZ00` on PHN16-71 often reports a static 98.0°C dummy value.
            if let Ok(cimv2) = locator.ConnectServer(
                &BSTR::from("ROOT\\CIMV2"),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            ) {
                let _ = CoSetProxyBlanket(
                    &cimv2,
                    10,
                    0,
                    None,
                    RPC_C_AUTHN_LEVEL_CALL,
                    RPC_C_IMP_LEVEL_IMPERSONATE,
                    None,
                    EOAC_NONE,
                );
                if let Ok(en) = cimv2.ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(
                        "SELECT Name, HighPrecisionTemperature FROM Win32_PerfFormattedData_Counters_ThermalZoneInformation",
                    ),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                ) {
                    let mut best: Option<f32> = None;
                    let mut objs = [const { None }; 8];
                    let mut returned = 0u32;
                    if en.Next(WBEM_INFINITE, &mut objs, &mut returned).ok().is_ok() {
                        for obj in objs.into_iter().take(returned as usize).flatten() {
                            let mut var = VARIANT::default();
                            if obj
                                .Get(&BSTR::from("HighPrecisionTemperature"), 0, &mut var, None, None)
                                .is_ok()
                            {
                                if let Ok(raw) = u32::try_from(&var) {
                                    if raw > 2732 && raw < 3882 {
                                        let c = (raw as f32 - 2732.0) / 10.0;
                                        let mut name_var = VARIANT::default();
                                        let is_tz01 = obj
                                            .Get(&BSTR::from("Name"), 0, &mut name_var, None, None)
                                            .is_ok()
                                            && BSTR::try_from(&name_var)
                                                .map(|s| s.to_string().contains("TZ01"))
                                                .unwrap_or(false);
                                        if is_tz01 {
                                            return Some(c);
                                        }
                                        best = Some(c);
                                    }
                                }
                            }
                        }
                    }
                    if best.is_some() {
                        return best;
                    }
                }
            }

            // 2. Fallback to `ROOT\WMI` `MSAcpi_ThermalZoneTemperature` (iterating all zones).
            let services: IWbemServices = locator
                .ConnectServer(
                    &BSTR::from("ROOT\\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .ok()?;
            CoSetProxyBlanket(
                &services,
                10,
                0,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .ok()?;

            let enumerator = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .ok()?;
            let mut objs = [const { None }; 8];
            let mut returned = 0u32;
            enumerator.Next(WBEM_INFINITE, &mut objs, &mut returned).ok().ok()?;
            let mut temps = Vec::new();
            for inst in objs.into_iter().take(returned as usize).flatten() {
                let mut var = VARIANT::default();
                if inst
                    .Get(&BSTR::from("CurrentTemperature"), 0, &mut var, None, None)
                    .is_ok()
                {
                    if let Ok(raw) = u32::try_from(&var) {
                        if raw > 2732 && raw < 3882 {
                            temps.push((raw as f32 - 2732.0) / 10.0);
                        }
                    }
                }
            }
            temps.into_iter().min_by(|a, b| a.total_cmp(b))
        })();
        if should_uninit {
            CoUninitialize();
        }
        temp
    }
}

#[cfg(not(windows))]
pub fn read_acpi_thermal_zone_c() -> Option<f32> {
    None
}

/// Spawns a background thread listening to `ROOT\WMI` `SELECT * FROM APGeEvent`.
/// Exits automatically when the receiver is dropped.
#[cfg(windows)]
pub fn spawn_apge_event_listener(
    tx: std::sync::mpsc::Sender<ApgeHardwareEvent>,
) -> std::thread::JoinHandle<()> {
    use std::ffi::c_void;
    use windows::core::{BSTR, VARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Ole::{
        SafeArrayAccessData, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData,
    };
    use windows::Win32::System::Variant::{VT_ARRAY, VT_UI1};
    use windows::Win32::System::Wmi::{
        IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY,
    };

    std::thread::spawn(move || unsafe {
        let hr_init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr_init.is_ok();

        let _ = (|| -> Result<(), ServiceError> {
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| ServiceError::Hardware(e.to_string()))?;
            let services: IWbemServices = locator
                .ConnectServer(
                    &BSTR::from("ROOT\\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(e.to_string()))?;
            CoSetProxyBlanket(
                &services,
                10,
                0,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .map_err(|e| ServiceError::Hardware(e.to_string()))?;

            let enumerator = services
                .ExecNotificationQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM APGeEvent"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|e| ServiceError::Hardware(e.to_string()))?;

            loop {
                let mut objs = [None; 1];
                let mut returned = 0u32;
                let _ = enumerator.Next(1000, &mut objs, &mut returned);
                if returned == 0 {
                    continue;
                }
                if let Some(inst) = objs[0].as_ref() {
                    let mut var = VARIANT::default();
                    if inst
                        .Get(&BSTR::from("EventDetail"), 0, &mut var, None, None)
                        .is_ok()
                    {
                        let raw = &var.as_raw().Anonymous.Anonymous;
                        if raw.vt == (VT_ARRAY | VT_UI1).0 {
                            let psa = raw
                                .Anonymous
                                .parray
                                .cast::<windows::Win32::System::Com::SAFEARRAY>();
                            if !psa.is_null() {
                                if let (Ok(lb), Ok(ub)) =
                                    (SafeArrayGetLBound(psa, 1), SafeArrayGetUBound(psa, 1))
                                {
                                    if ub >= lb {
                                        let len = (ub - lb + 1) as usize;
                                        let mut ptr: *mut c_void = std::ptr::null_mut();
                                        if SafeArrayAccessData(psa, &mut ptr).is_ok() {
                                            let slice =
                                                std::slice::from_raw_parts(ptr.cast::<u8>(), len);
                                            if let Some(ev) = decode_apge_event_detail(slice) {
                                                if tx.send(ev).is_err() {
                                                    let _ = SafeArrayUnaccessData(psa);
                                                    break;
                                                }
                                            }
                                            let _ = SafeArrayUnaccessData(psa);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        })();

        if should_uninit {
            CoUninitialize();
        }
    })
}

#[cfg(not(windows))]
pub fn spawn_apge_event_listener(
    _tx: std::sync::mpsc::Sender<ApgeHardwareEvent>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(|| {})
}

/// Spawns a best-effort background thread listening to `ROOT\WMI` `SELECT * FROM AcerGenericEvent`
/// for the PredatorSense launch key.
#[cfg(windows)]
pub fn spawn_acer_generic_event_listener(
    tx: std::sync::mpsc::Sender<ApgeHardwareEvent>,
) -> std::thread::JoinHandle<()> {
    use windows::core::BSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Wmi::{
        IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY,
    };

    std::thread::spawn(move || unsafe {
        let hr_init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr_init.is_ok();

        let _ = (|| -> Result<(), ServiceError> {
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| ServiceError::Hardware(e.to_string()))?;
            let services: IWbemServices = locator
                .ConnectServer(
                    &BSTR::from("ROOT\\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(e.to_string()))?;
            CoSetProxyBlanket(
                &services,
                10,
                0,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .map_err(|e| ServiceError::Hardware(e.to_string()))?;

            let enumerator = services
                .ExecNotificationQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM AcerGenericEvent"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|e| ServiceError::Hardware(e.to_string()))?;

            loop {
                let mut objs = [None; 1];
                let mut returned = 0u32;
                let _ = enumerator.Next(1000, &mut objs, &mut returned);
                if returned > 0 && tx.send(ApgeHardwareEvent::PredatorSenseKey).is_err() {
                    break;
                }
            }
            Ok(())
        })();

        if should_uninit {
            CoUninitialize();
        }
    })
}

#[cfg(not(windows))]
pub fn spawn_acer_generic_event_listener(
    _tx: std::sync::mpsc::Sender<ApgeHardwareEvent>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(|| {})
}

/// Calls `ROOT\WMI` `AcerGenericMethod` (`SetFunction` / `GetFunction`, `#71`).
#[cfg(windows)]
pub fn exec_acer_generic_method(method_name: &str, gm_input: u64) -> Result<u64, ServiceError> {
    use windows::core::{BSTR, VARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Wmi::{
        IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
    };

    unsafe {
        let hr_init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr_init.is_ok();

        let result = (|| -> Result<u64, ServiceError> {
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| ServiceError::Hardware(format!("WbemLocator failed: {e}")))?;
            let services: IWbemServices = locator
                .ConnectServer(
                    &BSTR::from("ROOT\\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ConnectServer ROOT\\WMI failed: {e}")))?;
            CoSetProxyBlanket(
                &services,
                10,
                0,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .map_err(|e| ServiceError::Hardware(format!("CoSetProxyBlanket failed: {e}")))?;

            let enumerator = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM AcerGenericMethod"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ExecQuery AcerGenericMethod failed: {e}")))?;

            let mut objs = [None; 1];
            let mut returned = 0u32;
            enumerator
                .Next(WBEM_INFINITE, &mut objs, &mut returned)
                .ok()
                .map_err(|e| ServiceError::Hardware(format!("AcerGenericMethod Next failed: {e}")))?;

            let instance = objs[0].as_ref().ok_or_else(|| {
                ServiceError::Hardware("AcerGenericMethod instance not found".to_string())
            })?;
            let mut path_var = VARIANT::default();
            instance
                .Get(&BSTR::from("__PATH"), 0, &mut path_var, None, None)
                .map_err(|e| ServiceError::Hardware(format!("Get __PATH failed: {e}")))?;
            let obj_path = BSTR::try_from(&path_var)
                .map_err(|e| ServiceError::Hardware(format!("__PATH not BSTR: {e}")))?;

            let mut class_def_opt = None;
            services
                .GetObject(
                    &BSTR::from("AcerGenericMethod"),
                    Default::default(),
                    None,
                    Some(&mut class_def_opt),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("GetObject AcerGenericMethod failed: {e}")))?;
            let class_def = class_def_opt
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("AcerGenericMethod class null".to_string()))?;

            let mut in_params_def = None;
            class_def
                .GetMethod(
                    &BSTR::from(method_name),
                    0,
                    &mut in_params_def,
                    std::ptr::null_mut(),
                )
                .map_err(|e| ServiceError::Hardware(format!("GetMethod {method_name} failed: {e}")))?;

            let in_params = in_params_def
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware(format!("missing in_params for {method_name}")))?
                .SpawnInstance(0)
                .map_err(|e| ServiceError::Hardware(format!("SpawnInstance failed: {e}")))?;

            let mut existing_var = VARIANT::default();
            let mut cim_type: i32 = 0;
            in_params
                .Get(&BSTR::from("uiInput"), 0, &mut existing_var, Some(&mut cim_type), None)
                .map_err(|e| ServiceError::Hardware(format!("Inspect uiInput failed: {e}")))?;

            let put_res = if cim_type == 3 || cim_type == 19 {
                let primary = VARIANT::from(gm_input as i32);
                match in_params.Put(&BSTR::from("uiInput"), 0, &primary, 0) {
                    Ok(()) => Ok(()),
                    Err(_) => {
                        let fallback = VARIANT::from(gm_input as u32);
                        in_params.Put(&BSTR::from("uiInput"), 0, &fallback, 0)
                    }
                }
            } else {
                let primary = VARIANT::from(BSTR::from(gm_input.to_string()));
                match in_params.Put(&BSTR::from("uiInput"), 0, &primary, 0) {
                    Ok(()) => Ok(()),
                    Err(_) => {
                        let fallback = VARIANT::from(gm_input);
                        in_params.Put(&BSTR::from("uiInput"), 0, &fallback, 0)
                    }
                }
            };
            put_res.map_err(|e| {
                ServiceError::Hardware(format!("Put uiInput failed (cim_type={cim_type}): {e}"))
            })?;

            let mut out_params = None;
            services
                .ExecMethod(
                    &obj_path,
                    &BSTR::from(method_name),
                    Default::default(),
                    None,
                    &in_params,
                    Some(&mut out_params),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ExecMethod {method_name} failed: {e}")))?;

            let mut out_val = 0u64;
            if let Some(out) = out_params {
                let mut out_var = VARIANT::default();
                if out
                    .Get(&BSTR::from("uiOutput"), 0, &mut out_var, None, None)
                    .is_ok()
                {
                    out_val = u64::try_from(&out_var)
                        .or_else(|_| u32::try_from(&out_var).map(|v| v as u64))
                        .or_else(|_| i32::try_from(&out_var).map(|v| v as u32 as u64))
                        .or_else(|_| {
                            BSTR::try_from(&out_var)
                                .ok()
                                .and_then(|s| s.to_string().trim().parse::<u64>().ok())
                                .ok_or(())
                        })
                        .unwrap_or(0);
                }
            }
            Ok(out_val)
        })();

        if should_uninit {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
pub fn exec_acer_generic_method(_method_name: &str, _gm_input: u64) -> Result<u64, ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

/// Reads 80% Battery Charge Limit via `ROOT\WMI` `BatteryControl::GetBatteryHealthControlStatus`.
#[cfg(windows)]
pub fn get_battery_charge_limit_80() -> Result<bool, ServiceError> {
    use std::ffi::c_void;
    use windows::core::{BSTR, VARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Ole::{
        SafeArrayAccessData, SafeArrayCreateVector, SafeArrayGetLBound, SafeArrayGetUBound,
        SafeArrayUnaccessData,
    };
    use windows::Win32::System::Variant::{VT_ARRAY, VT_UI1};
    use windows::Win32::System::Wmi::{
        IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
    };

    unsafe fn make_u8_array(bytes: &[u8]) -> Result<VARIANT, ServiceError> {
        let psa = SafeArrayCreateVector(VT_UI1, 0, bytes.len() as u32);
        if psa.is_null() {
            return Err(ServiceError::Hardware("SafeArrayCreateVector failed".to_string()));
        }
        let mut ptr: *mut c_void = std::ptr::null_mut();
        SafeArrayAccessData(psa, &mut ptr)
            .map_err(|e| ServiceError::Hardware(format!("SafeArrayAccessData failed: {e}")))?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        let _ = SafeArrayUnaccessData(psa);

        let var = VARIANT::default();
        let mut raw = *var.as_raw();
        raw.Anonymous.Anonymous.vt = (VT_ARRAY | VT_UI1).0;
        raw.Anonymous.Anonymous.Anonymous.parray = psa.cast();
        std::mem::forget(var);
        Ok(VARIANT::from_raw(raw))
    }

    unsafe fn read_u8_array(var: &VARIANT) -> Vec<u8> {
        let raw = &var.as_raw().Anonymous.Anonymous;
        if raw.vt != (VT_ARRAY | VT_UI1).0 {
            return Vec::new();
        }
        let psa = raw
            .Anonymous
            .parray
            .cast::<windows::Win32::System::Com::SAFEARRAY>();
        if psa.is_null() {
            return Vec::new();
        }
        let (Ok(lb), Ok(ub)) = (SafeArrayGetLBound(psa, 1), SafeArrayGetUBound(psa, 1)) else {
            return Vec::new();
        };
        if ub < lb {
            return Vec::new();
        }
        let len = (ub - lb + 1) as usize;
        let mut ptr: *mut c_void = std::ptr::null_mut();
        if SafeArrayAccessData(psa, &mut ptr).is_err() {
            return Vec::new();
        }
        let out = std::slice::from_raw_parts(ptr.cast::<u8>(), len).to_vec();
        let _ = SafeArrayUnaccessData(psa);
        out
    }

    unsafe {
        let hr_init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr_init.is_ok();

        let res = (|| -> Result<bool, ServiceError> {
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| ServiceError::Hardware(format!("WbemLocator failed: {e}")))?;
            let services: IWbemServices = locator
                .ConnectServer(
                    &BSTR::from("ROOT\\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ConnectServer failed: {e}")))?;
            CoSetProxyBlanket(
                &services,
                10,
                0,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .map_err(|e| ServiceError::Hardware(format!("CoSetProxyBlanket failed: {e}")))?;

            let enumerator = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM BatteryControl"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ExecQuery BatteryControl failed: {e}")))?;
            let mut objs = [None; 1];
            let mut returned = 0u32;
            enumerator
                .Next(WBEM_INFINITE, &mut objs, &mut returned)
                .ok()
                .map_err(|e| ServiceError::Hardware(format!("BatteryControl Next failed: {e}")))?;
            let instance = objs[0]
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("BatteryControl instance not found".to_string()))?;
            let mut path_var = VARIANT::default();
            instance
                .Get(&BSTR::from("__PATH"), 0, &mut path_var, None, None)
                .map_err(|e| ServiceError::Hardware(format!("Get __PATH failed: {e}")))?;
            let obj_path = BSTR::try_from(&path_var)
                .map_err(|e| ServiceError::Hardware(format!("__PATH not BSTR: {e}")))?;

            let mut class_def_opt = None;
            services
                .GetObject(
                    &BSTR::from("BatteryControl"),
                    Default::default(),
                    None,
                    Some(&mut class_def_opt),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("GetObject BatteryControl failed: {e}")))?;
            let class_def = class_def_opt
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("BatteryControl class null".to_string()))?;

            let method_bstr = BSTR::from("GetBatteryHealthControlStatus");
            let mut in_params_def = None;
            class_def
                .GetMethod(&method_bstr, 0, &mut in_params_def, std::ptr::null_mut())
                .map_err(|e| ServiceError::Hardware(format!("GetMethod failed: {e}")))?;
            let in_params = in_params_def
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("missing in_params".to_string()))?
                .SpawnInstance(0)
                .map_err(|e| ServiceError::Hardware(format!("SpawnInstance failed: {e}")))?;

            in_params
                .Put(&BSTR::from("uBatteryNo"), 0, &VARIANT::from(1u8), 0)
                .map_err(|e| ServiceError::Hardware(format!("Put uBatteryNo failed: {e}")))?;
            in_params
                .Put(&BSTR::from("uFunctionQuery"), 0, &VARIANT::from(1u8), 0)
                .map_err(|e| ServiceError::Hardware(format!("Put uFunctionQuery failed: {e}")))?;
            let reserved = make_u8_array(&[0u8, 0u8])?;
            in_params
                .Put(&BSTR::from("uReserved"), 0, &reserved, 0)
                .map_err(|e| ServiceError::Hardware(format!("Put uReserved failed: {e}")))?;

            let mut out_params = None;
            services
                .ExecMethod(
                    &obj_path,
                    &method_bstr,
                    Default::default(),
                    None,
                    &in_params,
                    Some(&mut out_params),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ExecMethod failed: {e}")))?;

            let out = out_params
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("missing out_params".to_string()))?;
            let mut ret_var = VARIANT::default();
            if out
                .Get(&BSTR::from("uReturn"), 0, &mut ret_var, None, None)
                .is_ok()
            {
                let ret_bytes = read_u8_array(&ret_var);
                if ret_bytes.first().copied().unwrap_or(0) != 0 {
                    return Err(ServiceError::Hardware(format!(
                        "GetBatteryHealthControlStatus returned error: {ret_bytes:?}"
                    )));
                }
            }
            let mut status_var = VARIANT::default();
            out.Get(&BSTR::from("uFunctionStatus"), 0, &mut status_var, None, None)
                .map_err(|e| ServiceError::Hardware(format!("Get uFunctionStatus failed: {e}")))?;
            let status_bytes = read_u8_array(&status_var);
            Ok(status_bytes.first().copied().unwrap_or(0) != 0)
        })();

        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

#[cfg(not(windows))]
pub fn get_battery_charge_limit_80() -> Result<bool, ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

/// Sets 80% Battery Charge Limit via `ROOT\WMI` `BatteryControl::SetBatteryHealthControl`.
#[cfg(windows)]
pub fn set_battery_charge_limit_80(enabled: bool) -> Result<(), ServiceError> {
    use std::ffi::c_void;
    use windows::core::{BSTR, VARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize,
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Ole::{
        SafeArrayAccessData, SafeArrayCreateVector, SafeArrayUnaccessData,
    };
    use windows::Win32::System::Variant::{VT_ARRAY, VT_UI1};
    use windows::Win32::System::Wmi::{
        IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
    };

    unsafe fn make_u8_array(bytes: &[u8]) -> Result<VARIANT, ServiceError> {
        let psa = SafeArrayCreateVector(VT_UI1, 0, bytes.len() as u32);
        if psa.is_null() {
            return Err(ServiceError::Hardware("SafeArrayCreateVector failed".to_string()));
        }
        let mut ptr: *mut c_void = std::ptr::null_mut();
        SafeArrayAccessData(psa, &mut ptr)
            .map_err(|e| ServiceError::Hardware(format!("SafeArrayAccessData failed: {e}")))?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        let _ = SafeArrayUnaccessData(psa);

        let var = VARIANT::default();
        let mut raw = *var.as_raw();
        raw.Anonymous.Anonymous.vt = (VT_ARRAY | VT_UI1).0;
        raw.Anonymous.Anonymous.Anonymous.parray = psa.cast();
        std::mem::forget(var);
        Ok(VARIANT::from_raw(raw))
    }

    unsafe {
        let hr_init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let should_uninit = hr_init.is_ok();

        let res = (|| -> Result<(), ServiceError> {
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| ServiceError::Hardware(format!("WbemLocator failed: {e}")))?;
            let services: IWbemServices = locator
                .ConnectServer(
                    &BSTR::from("ROOT\\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ConnectServer failed: {e}")))?;
            CoSetProxyBlanket(
                &services,
                10,
                0,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .map_err(|e| ServiceError::Hardware(format!("CoSetProxyBlanket failed: {e}")))?;

            let enumerator = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM BatteryControl"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ExecQuery BatteryControl failed: {e}")))?;
            let mut objs = [None; 1];
            let mut returned = 0u32;
            enumerator
                .Next(WBEM_INFINITE, &mut objs, &mut returned)
                .ok()
                .map_err(|e| ServiceError::Hardware(format!("BatteryControl Next failed: {e}")))?;
            let instance = objs[0]
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("BatteryControl instance not found".to_string()))?;
            let mut path_var = VARIANT::default();
            instance
                .Get(&BSTR::from("__PATH"), 0, &mut path_var, None, None)
                .map_err(|e| ServiceError::Hardware(format!("Get __PATH failed: {e}")))?;
            let obj_path = BSTR::try_from(&path_var)
                .map_err(|e| ServiceError::Hardware(format!("__PATH not BSTR: {e}")))?;

            let mut class_def_opt = None;
            services
                .GetObject(
                    &BSTR::from("BatteryControl"),
                    Default::default(),
                    None,
                    Some(&mut class_def_opt),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("GetObject BatteryControl failed: {e}")))?;
            let class_def = class_def_opt
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("BatteryControl class null".to_string()))?;

            let method_bstr = BSTR::from("SetBatteryHealthControl");
            let mut in_params_def = None;
            class_def
                .GetMethod(&method_bstr, 0, &mut in_params_def, std::ptr::null_mut())
                .map_err(|e| ServiceError::Hardware(format!("GetMethod failed: {e}")))?;
            let in_params = in_params_def
                .as_ref()
                .ok_or_else(|| ServiceError::Hardware("missing in_params".to_string()))?
                .SpawnInstance(0)
                .map_err(|e| ServiceError::Hardware(format!("SpawnInstance failed: {e}")))?;

            in_params
                .Put(&BSTR::from("uBatteryNo"), 0, &VARIANT::from(1u8), 0)
                .map_err(|e| ServiceError::Hardware(format!("Put uBatteryNo failed: {e}")))?;
            in_params
                .Put(&BSTR::from("uFunctionMask"), 0, &VARIANT::from(1u8), 0)
                .map_err(|e| ServiceError::Hardware(format!("Put uFunctionMask failed: {e}")))?;
            let status_u8 = if enabled { 1u8 } else { 0u8 };
            in_params
                .Put(&BSTR::from("uFunctionStatus"), 0, &VARIANT::from(status_u8), 0)
                .map_err(|e| ServiceError::Hardware(format!("Put uFunctionStatus failed: {e}")))?;
            let reserved = make_u8_array(&[0u8; 5])?;
            in_params
                .Put(&BSTR::from("uReservedIn"), 0, &reserved, 0)
                .map_err(|e| ServiceError::Hardware(format!("Put uReservedIn failed: {e}")))?;

            let mut out_params = None;
            services
                .ExecMethod(
                    &obj_path,
                    &method_bstr,
                    Default::default(),
                    None,
                    &in_params,
                    Some(&mut out_params),
                    None,
                )
                .map_err(|e| ServiceError::Hardware(format!("ExecMethod failed: {e}")))?;

            if let Some(out) = out_params {
                let mut ret_var = VARIANT::default();
                if out
                    .Get(&BSTR::from("uReturn"), 0, &mut ret_var, None, None)
                    .is_ok()
                {
                    let ret = u16::try_from(&ret_var).unwrap_or(0);
                    if ret != 0 {
                        return Err(ServiceError::Hardware(format!(
                            "SetBatteryHealthControl returned uReturn={ret}"
                        )));
                    }
                }
            }
            Ok(())
        })();

        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

#[cfg(not(windows))]
pub fn set_battery_charge_limit_80(_enabled: bool) -> Result<(), ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misc_setting_bit_packing() {
        assert_eq!(pack_misc_setting(1), 0x010B);
        assert_eq!(pack_misc_setting(0), 0x000B);
    }

    #[test]
    fn fan_speed_clamps_to_100() {
        assert_eq!(pack_fan_speed(0, 150), (100u64 << 8));
    }

    #[test]
    fn safearray_input_packing_and_output_unpacking() {
        let set_bytes = pack_input_bytes(methods::SET_GAMING_PROFILE, 4);
        assert_eq!(set_bytes, vec![4, 0, 0, 0, 0, 0, 0, 0]);

        let get_bytes = pack_input_bytes(methods::GET_GAMING_SYS_INFO, 2);
        assert_eq!(get_bytes, vec![2, 0, 0, 0]);

        let kb_bytes = pack_input_bytes(methods::SET_GAMING_KB_BACKLIGHT, 100);
        assert_eq!(kb_bytes.len(), 16);
        assert_eq!(kb_bytes[2], 100);
        assert_eq!(kb_bytes[7], 0x00);
        assert_eq!(kb_bytes[8], 0x03);
        assert_eq!(kb_bytes[9], 0x01);

        assert_eq!(pack_rgb_kb_zone(0x01, 0x11, 0x22, 0x33), 0x3322_1101);
        assert_eq!(
            decode_apge_event_detail(&[0x07, 0x04]),
            Some(ApgeHardwareEvent::TurboKey)
        );
        assert_eq!(
            decode_apge_event_detail(&[0x08, 0x01]),
            Some(ApgeHardwareEvent::AcStatus(true))
        );
        assert_eq!(pack_gaming_profile(5), 0x0500_0002);
        let led_en = pack_gaming_led_enable_12();
        assert_eq!(led_en.len(), 12);
        assert_eq!(led_en[0], 0x08);
        assert_eq!(led_en[5], 0x0F);
        let kb16 = pack_kb_backlight_16(1, 5, 100, 1, 0, 174, 199);
        assert_eq!(kb16[0], 1);
        assert_eq!(kb16[2], 100);
        assert_eq!(kb16[5..8], [0, 174, 199]);
        assert_eq!(kb16[8..10], [0x03, 0x01]);
        assert_eq!(pack_mux_setting(true), 0x0302);
        assert_eq!(pack_mux_setting(false), 0x0202);
        assert_eq!(pack_boot_sound(true), 0x0106);
        assert_eq!(pack_boot_sound(false), 0x0006);
        assert_eq!(pack_lcd_overdrive(true), 0x0001_0000_0000_0010);
        assert_eq!(pack_lcd_overdrive(false), 0x0000_0000_0000_0010);

        assert_eq!(unpack_output_bytes(&[0x34, 0x12, 0x00, 0x00]), 0x1234);
        assert_eq!(
            unpack_output_bytes(&[0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00]),
            1u64 << 40
        );
    }
}
