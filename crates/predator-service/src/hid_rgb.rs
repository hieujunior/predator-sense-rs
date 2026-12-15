//! USB HID 9-byte feature report builder for Acer / Sunrex / Darfon RGB keyboards
//! (`re-services-hardware.md` §2.3).

/// Known USB HID RGB vendor IDs from `RGBDevice.ini`.
pub const KNOWN_RGB_VIDS: [u16; 3] = [0x04F2, 0x05AF, 0x0D62];

/// Computes the 9-byte feature report checksum: `~(sum(buf[1..=7])) & 0xFF`.
pub fn hid_checksum(payload_7: &[u8; 7]) -> u8 {
    let sum: u8 = payload_7.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    !sum
}

/// Builds a 9-byte USB HID feature report `[0x00, b1..b7, checksum]`.
pub fn build_9byte_feature_report(payload_7: [u8; 7]) -> [u8; 9] {
    let csum = hid_checksum(&payload_7);
    [
        0x00,
        payload_7[0],
        payload_7[1],
        payload_7[2],
        payload_7[3],
        payload_7[4],
        payload_7[5],
        payload_7[6],
        csum,
    ]
}

/// Init/Mode packet observed in `AcerUSBController.dll`:
/// `[0x00, 0x12, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0xE5]`.
pub fn init_mode_report() -> [u8; 9] {
    build_9byte_feature_report([0x12, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00])
}

/// Effect/Brightness packet observed in `AcerUSBController.dll` / `DarfonUSBController.dll`:
/// `[0x00, 0x08, 0x02, 0x33, 0x05, param, 0x08, 0x01, checksum]`.
pub fn effect_brightness_report(param: u8) -> [u8; 9] {
    build_9byte_feature_report([0x08, 0x02, 0x33, 0x05, param, 0x08, 0x01])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_report_matches_observed_bytes() {
        assert_eq!(
            init_mode_report(),
            [0x00, 0x12, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0xE5]
        );
    }

    #[test]
    fn effect_report_checksum_matches_formula() {
        let rep = effect_brightness_report(0x10);
        assert_eq!(rep[0], 0x00);
        assert_eq!(rep[5], 0x10);
        assert_eq!(rep[8], !(0x10u8.wrapping_add(0x4B)));
    }
}
