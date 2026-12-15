//! NVIDIA `nvapi64.dll` FFI & `NvAPI_GPU_SetPstates20` (`0x0F4DAE6B`) for PHN16-71 GPU OC
//! (`re-services-hardware.md` §2.4 & `#52`).

use crate::ServiceError;

/// Verified `nvapi_QueryInterface` function IDs.
pub mod interface_ids {
    pub const NVAPI_INITIALIZE: u32 = 0x0150_E828;
    pub const NVAPI_ENUM_PHYSICAL_GPUS: u32 = 0xE5AC_921F;
    pub const NVAPI_GPU_GET_THERMAL_SETTINGS: u32 = 0xE364_0A56;
    pub const NVAPI_GPU_GET_ALL_CLOCK_FREQUENCIES: u32 = 0xDCB6_16C3;
    pub const NVAPI_GPU_GET_PSTATES20: u32 = 0x6FF8_1213;
    pub const NVAPI_GPU_SET_PSTATES20: u32 = 0x0F4D_AE6B;
    pub const NVAPI_GPU_GET_FULL_NAME: u32 = 0xCEEE_8E9F;
}

/// Safe PHN16-71 OC limits from `Predator PHN16-71.ini` (Turbo: +100 MHz core / +200 MHz VRAM).
pub const MAX_SAFE_CORE_OFFSET_MHZ: i32 = 100;
pub const MAX_SAFE_VRAM_OFFSET_MHZ: i32 = 200;

/// Size and version of `NV_GPU_PERF_PSTATES20_INFO` verified in `AcerHardwareService.exe` (`#52`).
pub const PSTATES20_INFO_SIZE: usize = 0x1CF8;
pub const PSTATES20_INFO_VERSION: u32 = 0x0003_1CF8;

/// Validates requested GPU OC offsets against PHN16-71 safe bounds.
pub fn validate_oc_offsets(core_mhz: i32, vram_mhz: i32) -> Result<(), ServiceError> {
    if !(0..=MAX_SAFE_CORE_OFFSET_MHZ).contains(&core_mhz) {
        return Err(ServiceError::Hardware(format!(
            "core OC offset {core_mhz} MHz outside safe PHN16-71 range 0..={MAX_SAFE_CORE_OFFSET_MHZ}"
        )));
    }
    if !(0..=MAX_SAFE_VRAM_OFFSET_MHZ).contains(&vram_mhz) {
        return Err(ServiceError::Hardware(format!(
            "VRAM OC offset {vram_mhz} MHz outside safe PHN16-71 range 0..={MAX_SAFE_VRAM_OFFSET_MHZ}"
        )));
    }
    Ok(())
}

/// Builds the exact `0x1CF8`-byte `NV_GPU_PERF_PSTATES20_INFO` buffer (`#52`):
/// - `0x00`: `version = 0x0003_1CF8`
/// - `0x04`: `flags = 1`
/// - `0x08`: `numPstates = 1`
/// - `0x0C`: `numClocks = 2`
/// - `0x10`: `numBaseVoltages = 0`
/// - `0x14`: `pstates[0].pstateId = 0`, `0x18`: `flags = 1`
/// - `0x1C`: `clocks[0]` (`domainId = 0`, `flags = 1`, `0x28`: `core_oc_mhz * 1000` kHz)
/// - `0x48`: `clocks[1]` (`domainId = 4`, `flags = 1`, `0x54`: `ram_oc_mhz * 1000` kHz)
pub fn build_pstates20_buffer(core_oc_mhz: i32, ram_oc_mhz: i32) -> [u8; PSTATES20_INFO_SIZE] {
    let mut buf = [0u8; PSTATES20_INFO_SIZE];
    write_u32_le(&mut buf, 0x00, PSTATES20_INFO_VERSION);
    write_u32_le(&mut buf, 0x04, 1); // flags (bIsEditable)
    write_u32_le(&mut buf, 0x08, 1); // numPstates
    write_u32_le(&mut buf, 0x0C, 2); // numClocks
    write_u32_le(&mut buf, 0x10, 0); // numBaseVoltages

    // pstates[0]: P0
    write_u32_le(&mut buf, 0x14, 0); // pstateId = P0
    write_u32_le(&mut buf, 0x18, 1); // flags

    // clocks[0]: Graphics Core (domainId = 0)
    write_u32_le(&mut buf, 0x1C, 0); // domainId = GRAPHICS
    write_u32_le(&mut buf, 0x20, 0); // typeId = 0
    write_u32_le(&mut buf, 0x24, 1); // flags
    write_i32_le(&mut buf, 0x28, core_oc_mhz.saturating_mul(1000));

    // clocks[1]: Memory / VRAM (domainId = 4)
    write_u32_le(&mut buf, 0x48, 4); // domainId = MEMORY
    write_u32_le(&mut buf, 0x4C, 0); // typeId = 0
    write_u32_le(&mut buf, 0x50, 1); // flags
    write_i32_le(&mut buf, 0x54, ram_oc_mhz.saturating_mul(1000));

    buf
}

/// Parses `(core_oc_mhz, ram_oc_mhz)` from a `PSTATES20_INFO` buffer (looking up P0 Graphics=0 & Memory=4).
pub fn parse_pstates20_deltas(buf: &[u8; PSTATES20_INFO_SIZE]) -> (i32, i32) {
    let num_pstates = read_u32_le(buf, 0x08).min(16);
    let num_clocks = read_u32_le(buf, 0x0C).min(8);

    let mut core_mhz = 0i32;
    let mut ram_mhz = 0i32;

    if num_pstates > 0 {
        for clk_idx in 0..num_clocks as usize {
            let base = 0x1C + clk_idx * 0x2C;
            if base + 0x10 > buf.len() {
                break;
            }
            let domain_id = read_u32_le(buf, base);
            let delta_khz = read_i32_le(buf, base + 0x0C);
            match domain_id {
                0 => core_mhz = delta_khz / 1000,
                4 => ram_mhz = delta_khz / 1000,
                _ => {}
            }
        }
    }
    (core_mhz, ram_mhz)
}

fn write_u32_le(buf: &mut [u8], offset: usize, val: u32) {
    buf[offset..offset + 4].copy_from_slice(&val.to_le_bytes());
}

fn write_i32_le(buf: &mut [u8], offset: usize, val: i32) {
    buf[offset..offset + 4].copy_from_slice(&val.to_le_bytes());
}

fn read_u32_le(buf: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

fn read_i32_le(buf: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

#[cfg(windows)]
struct NvApiSession {
    query: unsafe extern "C" fn(u32) -> *const std::ffi::c_void,
    gpu_handle: *mut std::ffi::c_void,
}

#[cfg(windows)]
impl NvApiSession {
    unsafe fn open() -> Result<Self, ServiceError> {
        use std::ffi::c_void;
        use windows::core::s;
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

        let module = LoadLibraryA(s!("nvapi64.dll"))
            .map_err(|e| ServiceError::Hardware(format!("nvapi64.dll load failed: {e}")))?;
        let proc = GetProcAddress(module, s!("nvapi_QueryInterface"))
            .ok_or_else(|| ServiceError::Hardware("nvapi_QueryInterface not found".to_string()))?;

        let query: unsafe extern "C" fn(u32) -> *const c_void = std::mem::transmute(proc);

        let init_ptr = query(interface_ids::NVAPI_INITIALIZE);
        if init_ptr.is_null() {
            return Err(ServiceError::Hardware("NvAPI_Initialize missing".to_string()));
        }
        let nv_init: unsafe extern "C" fn() -> i32 = std::mem::transmute(init_ptr);
        let status = nv_init();
        if status != 0 {
            return Err(ServiceError::Hardware(format!(
                "NvAPI_Initialize failed: {status}"
            )));
        }

        let enum_ptr = query(interface_ids::NVAPI_ENUM_PHYSICAL_GPUS);
        if enum_ptr.is_null() {
            return Err(ServiceError::Hardware(
                "NvAPI_EnumPhysicalGPUs missing".to_string(),
            ));
        }
        let nv_enum: unsafe extern "C" fn(*mut *mut c_void, *mut u32) -> i32 =
            std::mem::transmute(enum_ptr);
        let mut handles = [std::ptr::null_mut::<c_void>(); 64];
        let mut count = 0u32;
        let status = nv_enum(handles.as_mut_ptr(), &mut count);
        if status != 0 || count == 0 || handles[0].is_null() {
            return Err(ServiceError::Hardware(format!(
                "NvAPI_EnumPhysicalGPUs failed: status={status}, count={count}"
            )));
        }

        Ok(Self {
            query,
            gpu_handle: handles[0],
        })
    }
}

/// Applies NVIDIA GPU core & VRAM clock offsets (MHz) via `NvAPI_GPU_SetPstates20` (`0x0F4DAE6B`).
#[cfg(windows)]
pub fn apply_gpu_oc(core_mhz: i32, vram_mhz: i32) -> Result<(), ServiceError> {
    use std::ffi::c_void;
    validate_oc_offsets(core_mhz, vram_mhz)?;

    unsafe {
        let sess = NvApiSession::open()?;
        let set_ptr = (sess.query)(interface_ids::NVAPI_GPU_SET_PSTATES20);
        if set_ptr.is_null() {
            return Err(ServiceError::Hardware(
                "NvAPI_GPU_SetPstates20 missing".to_string(),
            ));
        }
        let nv_set: unsafe extern "C" fn(*mut c_void, *const u8) -> i32 =
            std::mem::transmute(set_ptr);
        let buf = build_pstates20_buffer(core_mhz, vram_mhz);
        let status = nv_set(sess.gpu_handle, buf.as_ptr());
        if status != 0 {
            return Err(ServiceError::Hardware(format!(
                "NvAPI_GPU_SetPstates20({core_mhz}, {vram_mhz}) failed: status={status}"
            )));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn apply_gpu_oc(_core_mhz: i32, _vram_mhz: i32) -> Result<(), ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

/// Reads current NVIDIA GPU core & VRAM clock offsets (MHz) via `NvAPI_GPU_GetPstates20` (`0x6FF81213`).
#[cfg(windows)]
pub fn get_gpu_oc() -> Result<(i32, i32), ServiceError> {
    use std::ffi::c_void;

    unsafe {
        let sess = NvApiSession::open()?;
        let get_ptr = (sess.query)(interface_ids::NVAPI_GPU_GET_PSTATES20);
        if get_ptr.is_null() {
            return Err(ServiceError::Hardware(
                "NvAPI_GPU_GetPstates20 missing".to_string(),
            ));
        }
        let nv_get: unsafe extern "C" fn(*mut c_void, *mut u8) -> i32 =
            std::mem::transmute(get_ptr);
        let mut buf = [0u8; PSTATES20_INFO_SIZE];
        write_u32_le(&mut buf, 0x00, PSTATES20_INFO_VERSION);
        let status = nv_get(sess.gpu_handle, buf.as_mut_ptr());
        if status != 0 {
            return Err(ServiceError::Hardware(format!(
                "NvAPI_GPU_GetPstates20 failed: status={status}"
            )));
        }
        Ok(parse_pstates20_deltas(&buf))
    }
}

#[cfg(not(windows))]
pub fn get_gpu_oc() -> Result<(i32, i32), ServiceError> {
    Err(ServiceError::LiveBackendUnavailable)
}

/// Checks whether `nvapi64.dll` can be loaded and `nvapi_QueryInterface` resolved.
#[cfg(windows)]
pub fn probe_nvapi_available() -> bool {
    use windows::core::s;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    unsafe {
        let Ok(module) = LoadLibraryA(s!("nvapi64.dll")) else {
            return false;
        };
        GetProcAddress(module, s!("nvapi_QueryInterface")).is_some()
    }
}

#[cfg(not(windows))]
pub fn probe_nvapi_available() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oc_bounds_accept_turbo_and_reject_excess() {
        assert!(validate_oc_offsets(0, 0).is_ok());
        assert!(validate_oc_offsets(100, 200).is_ok());
        assert!(validate_oc_offsets(150, 200).is_err());
        assert!(validate_oc_offsets(100, 300).is_err());
    }

    #[test]
    fn pstates20_buffer_layout_matches_re_spec() {
        let buf = build_pstates20_buffer(100, 200);
        assert_eq!(buf.len(), 0x1CF8);
        assert_eq!(read_u32_le(&buf, 0x00), 0x0003_1CF8);
        assert_eq!(read_u32_le(&buf, 0x08), 1);
        assert_eq!(read_u32_le(&buf, 0x0C), 2);
        assert_eq!(read_u32_le(&buf, 0x1C), 0);
        assert_eq!(read_i32_le(&buf, 0x28), 100_000);
        assert_eq!(read_u32_le(&buf, 0x48), 4);
        assert_eq!(read_i32_le(&buf, 0x54), 200_000);
        assert_eq!(parse_pstates20_deltas(&buf), (100, 200));
    }
}
