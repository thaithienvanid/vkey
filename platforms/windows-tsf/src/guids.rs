/// Windows Vietnamese Language Identifier (`vi-VN`).
pub const LANGID_VIETNAMESE: u16 = 0x042A;

/// Deterministic COM CLSID string for VKey's TSF Text Service.
pub const CLSID_VKEY_STR: &str = "{8B4E3C12-9F2A-4D7E-A615-5E2C89D14B70}";

#[cfg(target_os = "windows")]
pub const CLSID_VKEY_TEXT_SERVICE: windows_core::GUID =
    windows_core::GUID::from_u128(0x8b4e3c12_9f2a_4d7e_a615_5e2c89d14b70);

/// Language profile of the Vietnamese keyboard.
#[cfg(target_os = "windows")]
pub const GUID_VKEY_PROFILE_VI: windows_core::GUID =
    windows_core::GUID::from_u128(0xc3a72104_6e8b_49d2_95f1_7a4d3e8b2c01);

/// TSF global compartment holding the V/E mode shared by all applications.
#[cfg(target_os = "windows")]
pub const GUID_VKEY_COMPARTMENT_MODE: windows_core::GUID =
    windows_core::GUID::from_u128(0x2f1d9a5e_70c4_4b1b_8d3a_c6e2914f7b02);

/// Display attributes of the composition: with and without an underline.
#[cfg(target_os = "windows")]
pub const GUID_VKEY_ATTR_UNDERLINE: windows_core::GUID =
    windows_core::GUID::from_u128(0x5b7e0c33_19d8_4e6f_a2b4_08f3d15c7e03);
#[cfg(target_os = "windows")]
pub const GUID_VKEY_ATTR_PLAIN: windows_core::GUID =
    windows_core::GUID::from_u128(0x9c4a6f18_e2b7_43d5_b061_7d2f8ae0c404);
