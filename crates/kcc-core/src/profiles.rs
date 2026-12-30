//! Device display profiles mirroring KCC's `ProfileData`.

/// Static display specification for an e-reader target device.
#[derive(Debug, Clone, Copy)]
pub struct DeviceProfile {
    pub code: &'static str,
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
    pub default_gamma: f32,
    pub supports_color: bool,
}

pub const PROFILES: &[DeviceProfile] = &[
    DeviceProfile {
        code: "KPW5",
        label: "Kindle Paperwhite 5 / 11th Gen (SE)",
        width: 1236,
        height: 1648,
        default_gamma: 1.8,
        supports_color: false,
    },
    DeviceProfile {
        code: "KPW",
        label: "Kindle Paperwhite 3/4 / Oasis 1",
        width: 1072,
        height: 1448,
        default_gamma: 1.8,
        supports_color: false,
    },
    DeviceProfile {
        code: "KO",
        label: "Kindle Oasis 2/3",
        width: 1264,
        height: 1680,
        default_gamma: 1.8,
        supports_color: false,
    },
    DeviceProfile {
        code: "KS",
        label: "Kindle Scribe",
        width: 1860,
        height: 2480,
        default_gamma: 1.8,
        supports_color: false,
    },
    DeviceProfile {
        code: "KCS",
        label: "Kindle Colorsoft",
        width: 1264,
        height: 1680,
        default_gamma: 1.0,
        supports_color: true,
    },
    DeviceProfile {
        code: "KV",
        label: "Kindle Voyage",
        width: 1072,
        height: 1448,
        default_gamma: 1.8,
        supports_color: false,
    },
    DeviceProfile {
        code: "K11",
        label: "Kindle 11 (2022/2024)",
        width: 1072,
        height: 1448,
        default_gamma: 1.8,
        supports_color: false,
    },
    DeviceProfile {
        code: "KoLC",
        label: "Kobo Libra Colour",
        width: 1264,
        height: 1680,
        default_gamma: 1.0,
        supports_color: true,
    },
    DeviceProfile {
        code: "KoL",
        label: "Kobo Libra H2O / 2",
        width: 1264,
        height: 1680,
        default_gamma: 1.8,
        supports_color: false,
    },
    DeviceProfile {
        code: "KoS",
        label: "Kobo Sage",
        width: 1440,
        height: 1920,
        default_gamma: 1.8,
        supports_color: false,
    },
    DeviceProfile {
        code: "KoC",
        label: "Kobo Clara HD / 2E / BW",
        width: 1072,
        height: 1448,
        default_gamma: 1.8,
        supports_color: false,
    },
    DeviceProfile {
        code: "RM2",
        label: "reMarkable 2",
        width: 1404,
        height: 1872,
        default_gamma: 1.0,
        supports_color: false,
    },
];

pub fn find_profile(code: &str) -> Option<&'static DeviceProfile> {
    PROFILES
        .iter()
        .find(|p| p.code.eq_ignore_ascii_case(code))
}
