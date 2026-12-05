use serde::Deserialize;
use stm32_data_serde::chip::core::peripheral::{Pin, Usb, UsbPhy};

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
            .cloned()
            .unwrap_or_else(|| panic!("no usb capability rule matched {key}"))
    }
}

/// Fill the transceiver capabilities from the peripheral's pin signals.
///
/// The USB core table records what the controller supports; the package and
/// die decide which of those signals are actually bonded out. Deriving them
/// from the generated pin list keeps package variants honest without having
/// to add a rule per package.
pub fn apply_pin_capabilities(usb: &mut Usb, pins: &[Pin]) {
    if pins.is_empty() {
        return;
    }

    usb.vbus_sensing = pins.iter().any(|p| p.signal == "VBUS");
    usb.id_pin = pins.iter().any(|p| p.signal == "ID");
    usb.sof_output = pins.iter().any(|p| p.signal == "SOF");

    usb.phys.clear();
    usb.phys.push(UsbPhy::Internal);
    if pins.iter().any(|p| p.signal.starts_with("ULPI_")) {
        usb.phys.push(UsbPhy::Ulpi);
    }
}

#[cfg(test)]
mod tests {
    use stm32_data_serde::chip::core::peripheral::{UsbEndpointType, UsbKind, UsbPhy, UsbSpeed};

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
        assert_eq!(f407_fs.in_endpoints, 4);
        assert_eq!(f407_fs.out_endpoints, 4);
        assert_eq!(f407_fs.max_packet_size_bulk, 64);
        assert_eq!(f407_fs.max_packet_size_interrupt, 64);
        assert_eq!(f407_fs.max_packet_size_iso, 1023);
        assert!(f407_fs.host_ptx_fifo);
        assert_eq!(f407_fs.host_rx_fifo_margin_words, 30);
        assert_eq!(f407_fs.phys, vec![UsbPhy::Internal]);
        assert!(f407_fs.double_buffer_types.is_empty());

        let f407_hs = usb.peripheral_usb("STM32F407VG", "USB_OTG_HS").unwrap();
        assert_eq!(f407_hs.device_endpoints, 6);
        assert_eq!(f407_hs.host_channels, 12);
        assert_eq!(f407_hs.ram_words, Some(1024));
        assert_eq!(f407_hs.in_endpoints, 6);
        assert_eq!(f407_hs.max_packet_size_bulk, 512);
        assert_eq!(f407_hs.max_packet_size_interrupt, 1024);
        assert_eq!(f407_hs.max_packet_size_iso, 1024);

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
        assert_eq!(
            g0.double_buffer_types,
            vec![UsbEndpointType::Bulk, UsbEndpointType::Isochronous]
        );
        assert_eq!(g0.double_buffer_max_packet_size, 1023);
        assert!(!g0.host_ptx_fifo);
        assert_eq!(g0.host_rx_fifo_margin_words, 0);
        let u0 = usb.peripheral_usb("STM32U083RC", "USB").unwrap();
        assert_eq!(u0.ram_bytes, Some(1024));
        let f3_v2 = usb.peripheral_usb("STM32F303RE", "USB").unwrap();
        assert_eq!(f3_v2.ram_bytes, Some(1024));
        assert!(f3_v2.double_buffer_types.is_empty());
        assert_eq!(f3_v2.double_buffer_max_packet_size, 0);
        let f3_v1 = usb.peripheral_usb("STM32F303CC", "USB").unwrap();
        assert_eq!(f3_v1.ram_bytes, Some(512));

        // A USB peripheral with no matching rule must fail loudly.
        let no_rule = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            usb.peripheral_usb("STM32XXXXXX", "USB")
        }));
        assert!(no_rule.is_err());
    }

    #[test]
    fn test_usb_pin_capabilities() {
        crate::util::chdir_repo_root();
        let mut usb = ChipUsb::new().peripheral_usb("STM32F407VG", "USB_OTG_HS").unwrap();
        usb.phys.clear();
        usb.vbus_sensing = false;
        usb.id_pin = false;
        usb.sof_output = false;

        let pins = ["VBUS", "ID", "SOF", "ULPI_CK", "ULPI_D0"].map(|signal| Pin {
            pin: "PA0".into(),
            signal: signal.into(),
            af: None,
        });
        apply_pin_capabilities(&mut usb, &pins);

        assert!(usb.vbus_sensing);
        assert!(usb.id_pin);
        assert!(usb.sof_output);
        assert_eq!(usb.phys, vec![UsbPhy::Internal, UsbPhy::Ulpi]);
    }
}
