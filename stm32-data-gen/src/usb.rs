use serde::Deserialize;
use stm32_data_serde::chip::core::peripheral::Usb;

use crate::config::load_yaml;
use crate::util::new_regex_map;

#[derive(Deserialize)]
struct Rule {
    #[serde(rename = "match")]
    pattern: String,
    usb: Option<Usb>,
}

/// Per-peripheral USB capabilities loaded from `data/usb.yaml`.
///
/// The table describes hardware facts only (endpoint/channel counts, packet RAM
/// size, FIFO constraints). The driver decides how to divide that RAM.
pub struct ChipUsb {
    /// `{chip}:{peripheral}` -> capabilities, or `None` for out-of-scope parts.
    map: regex_map::RegexMap<Option<Usb>>,
}

impl ChipUsb {
    pub fn new() -> Self {
        let rules: Vec<Rule> = load_yaml("data/usb.yaml");
        Self {
            map: new_regex_map(rules.into_iter().map(|r| (r.pattern, r.usb))),
        }
    }

    /// Resolve the capabilities of a peripheral whose register kind is `usb` or `otg`.
    ///
    /// Panics if no rule matches. Every USB peripheral must be described
    /// explicitly (or marked `usb: null`), so a new chip cannot silently get
    /// guessed FIFO sizes.
    pub fn peripheral_usb(&self, chip_name: &str, peripheral: &str) -> Option<Usb> {
        let key = format!("{chip_name}:{peripheral}");
        self.map
            .get(&key)
            .next()
            .copied()
            .unwrap_or_else(|| panic!("no usb capability rule matched {key}"))
    }
}

#[cfg(test)]
mod tests {
    use stm32_data_serde::chip::core::peripheral::{UsbKind, UsbSpeed};

    use super::*;

    #[test]
    fn test_usb_rules() {
        crate::util::chdir_repo_root();
        let usb = ChipUsb::new();

        // Classic F4: two small OTG cores.
        let f407_fs = usb.peripheral_usb("STM32F407VG", "USB_OTG_FS").unwrap();
        assert_eq!(f407_fs.kind, UsbKind::Otg);
        assert_eq!(f407_fs.speed, UsbSpeed::Full);
        assert_eq!(f407_fs.device_endpoints, 4);
        assert_eq!(f407_fs.host_channels, 8);
        assert_eq!(f407_fs.ram_words, Some(320));

        let f407_hs = usb.peripheral_usb("STM32F407VG", "USB_OTG_HS").unwrap();
        assert_eq!(f407_hs.device_endpoints, 6);
        assert_eq!(f407_hs.host_channels, 12);
        assert_eq!(f407_hs.ram_words, Some(1024));

        // F446 has the larger FS/HS pair.
        let f446_fs = usb.peripheral_usb("STM32F446ZE", "USB_OTG_FS").unwrap();
        assert_eq!(f446_fs.device_endpoints, 6);
        assert_eq!(f446_fs.host_channels, 12);
        assert_eq!(f446_fs.ram_words, Some(320));
        let f446_hs = usb.peripheral_usb("STM32F446ZE", "USB_OTG_HS").unwrap();
        assert_eq!(f446_hs.device_endpoints, 9);
        assert_eq!(f446_hs.host_channels, 16);

        // H743's "USB_OTG_FS" is the second 4 KB OTG core in FS mode.
        let h743_fs = usb.peripheral_usb("STM32H743ZI", "USB_OTG_FS").unwrap();
        assert_eq!(h743_fs.speed, UsbSpeed::Full);
        assert_eq!(h743_fs.device_endpoints, 9);
        assert_eq!(h743_fs.ram_words, Some(1024));

        // H7R/S has a real 1.25 KB FS core.
        let h7rs_fs = usb.peripheral_usb("STM32H7R3A8", "USB_OTG_FS").unwrap();
        assert_eq!(h7rs_fs.device_endpoints, 6);
        assert_eq!(h7rs_fs.host_channels, 12);
        assert_eq!(h7rs_fs.ram_words, Some(320));

        // N6 exposes two identical HS instances.
        let n6_hs1 = usb.peripheral_usb("STM32N657X0", "USB1_OTG_HS").unwrap();
        let n6_hs2 = usb.peripheral_usb("STM32N657X0", "USB2_OTG_HS").unwrap();
        assert_eq!(n6_hs1, n6_hs2);
        assert_eq!(n6_hs1.ram_words, Some(1024));

        // PMA cores: 8 endpoints/channels, size from the USBRAM block.
        let g0 = usb.peripheral_usb("STM32G0B1RE", "USB").unwrap();
        assert_eq!(g0.kind, UsbKind::Pma);
        assert_eq!(g0.ram_bytes, Some(2048));
        assert_eq!(g0.pma_granularity, Some(4));
        assert!(g0.double_buffer);
        let u0 = usb.peripheral_usb("STM32U083RC", "USB").unwrap();
        assert_eq!(u0.ram_bytes, Some(1024));
        let f3_v2 = usb.peripheral_usb("STM32F303RE", "USB").unwrap();
        assert_eq!(f3_v2.ram_bytes, Some(1024));
        assert!(!f3_v2.double_buffer);
        let f3_v1 = usb.peripheral_usb("STM32F303CC", "USB").unwrap();
        assert_eq!(f3_v1.ram_bytes, Some(512));

        // A USB peripheral with no matching rule must fail loudly.
        let no_rule = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            usb.peripheral_usb("STM32XXXXXX", "USB")
        }));
        assert!(no_rule.is_err());
    }
}
