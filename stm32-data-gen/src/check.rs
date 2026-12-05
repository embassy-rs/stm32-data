use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use stm32_data_serde::Chip;
use stm32_data_serde::chip::TempCalibration;
use stm32_data_serde::chip::core::peripheral::{Usb, UsbEndpointType, UsbKind, UsbPhy, UsbSpeed};

pub fn check(chip: &Chip) {
    match &chip.power {
        Some(power) => {
            assert!(!power.modes.is_empty(), "{}: power.modes is empty", chip.name);
            let mut seen = HashSet::new();
            for mode in &power.modes {
                assert!(
                    seen.insert(mode.kind),
                    "{}: duplicate power mode {:?}",
                    chip.name,
                    mode.kind
                );
            }
        }
        None => {
            assert!(
                chip.name.starts_with("STM32MP1"),
                "{}: missing chip power descriptor in data/low_power.yaml",
                chip.name
            );
        }
    }

    // DMA controllers that may only reach part of the chip's memory, collected
    // across all cores (dual-core chips list their DMA controllers per core).
    let dma_instances: HashSet<&str> = chip
        .cores
        .iter()
        .flat_map(|core| &core.dma_channels)
        .map(|ch| ch.dma.as_str())
        .collect();

    for core in &chip.cores {
        let peris = mapify(&core.peripherals, |p| &p.name);

        // Every peripheral with a USB register block must carry capabilities
        // from `data/usb.yaml`. The generator already panics on a missing rule;
        // this also catches `usb: null` on a real USB peripheral and rejects
        // descriptors that contradict the register block or the USBRAM size.
        let usbram = peris
            .iter()
            .find(|(name, _)| name.as_str() == "USBRAM")
            .and_then(|(_, p)| p.registers.as_ref())
            .map(|r| r.version.as_str());
        for p in &core.peripherals {
            let reg_kind = p.registers.as_ref().map(|r| r.kind.as_str());
            let is_usb = matches!(reg_kind, Some("usb" | "otg"));
            match &p.usb {
                Some(u) => {
                    assert!(
                        is_usb,
                        "{}: peripheral {} has usb capabilities but register kind is {:?}",
                        chip.name, p.name, reg_kind
                    );
                    check_usb(&chip.name, p, u, usbram);
                }
                None => assert!(
                    !is_usb || chip.name.starts_with("STM32MP1"),
                    "{}: missing usb capabilities for {} (add it to data/usb.yaml, or `usb: null` if out of scope)",
                    chip.name,
                    p.name
                ),
            }
        }
        // Each channel should have its own interrupt signal, except for MDMA, which uses one GLOBAL interrupt
        for ch in core.dma_channels.iter().filter(|ch| !ch.name.starts_with("MDMA")) {
            let dma = peris.get(&ch.dma).unwrap();
            let signal = ch.name.strip_prefix(&format!("{}_", dma.name)).unwrap();
            if !dma.interrupts.iter().any(|i| i.signal == signal) {
                panic!("{}: missing irq for ch {}", chip.name, ch.name);
            }
        }

        // A DMA controller with restricted memory access carries an explicit
        // list of the regions it may reach. It must be non-empty, must only be
        // set on an actual DMA controller, and every listed region must exist
        // in every memory variant of the chip. Absent (the default, not
        // serialized) means the controller can access all regions.
        for p in &core.peripherals {
            let Some(regions) = &p.dma_memory_regions else { continue };
            assert!(
                !regions.is_empty(),
                "{}: {}.dma_memory_regions is empty; omit the field to mean all regions",
                chip.name,
                p.name
            );
            assert!(
                dma_instances.contains(p.name.as_str()),
                "{}: {}.dma_memory_regions set on a peripheral that is not a DMA controller",
                chip.name,
                p.name
            );
            for variant in &chip.memory {
                for region in regions {
                    assert!(
                        variant.iter().any(|m| &m.name == region),
                        "{}: {}.dma_memory_regions lists region {region:?} that is missing from a memory variant",
                        chip.name,
                        p.name
                    );
                }
            }
        }

        // Peripherals sharing an RCC enable bit must agree on their Stop-mode capability
        // (historically flagged in embassy-stm32/build.rs as a refcount-leak hazard).
        let mut by_enable: HashMap<(&str, &str), (&str, _)> = HashMap::new();
        for p in &core.peripherals {
            let Some(rcc) = &p.rcc else { continue };
            let key = (rcc.enable.register.as_str(), rcc.enable.field.as_str());
            if let Some((prev_name, prev_modes)) = by_enable.get(&key) {
                assert_eq!(
                    *prev_modes, rcc.low_power.modes,
                    "{}: peripherals {} and {} share RCC enable {}.{} with conflicting Stop modes ({:?} vs {:?})",
                    chip.name, prev_name, p.name, key.0, key.1, prev_modes, rcc.low_power.modes
                );
            } else {
                by_enable.insert(key, (&p.name, rcc.low_power.modes));
            }
        }

        let has_vrefintcal = peris.contains_key(&"VREFINTCAL".to_string());
        let has_tscal1 = peris.contains_key(&"TS_CAL1".to_string());
        let has_tscal2 = peris.contains_key(&"TS_CAL2".to_string());

        match &chip.adc_calibration {
            None => {
                assert!(
                    !has_vrefintcal && !has_tscal1 && !has_tscal2,
                    "{}: has calibration peripherals but adc_calibration is None",
                    chip.name
                );
            }
            Some(cal) => {
                assert_eq!(
                    cal.vrefint.is_some(),
                    has_vrefintcal,
                    "{}: adc_calibration.vrefint mismatch with VREFINTCAL peripheral",
                    chip.name
                );
                match &cal.temp {
                    Some(TempCalibration::TwoPoint(_)) => {
                        assert!(
                            has_tscal1 && has_tscal2,
                            "{}: TwoPoint temp calibration requires TS_CAL1 and TS_CAL2",
                            chip.name
                        );
                    }
                    Some(TempCalibration::OnePoint(_)) => {
                        assert!(
                            has_tscal1 && !has_tscal2,
                            "{}: OnePoint temp calibration requires TS_CAL1 without TS_CAL2",
                            chip.name
                        );
                    }
                    Some(TempCalibration::Nominal(_)) | None => {
                        assert!(
                            !has_tscal1 && !has_tscal2,
                            "{}: Nominal/None temp calibration must not have TS_CAL1/TS_CAL2",
                            chip.name
                        );
                    }
                }
            }
        }
    }
}

fn check_usb(chip_name: &str, p: &stm32_data_serde::chip::core::Peripheral, u: &Usb, usbram: Option<&str>) {
    assert!(
        u.device_endpoints >= 1,
        "{}: {}: device_endpoints is 0",
        chip_name,
        p.name
    );
    assert!(u.host_channels >= 1, "{}: {}: host_channels is 0", chip_name, p.name);

    let (bulk, interrupt, iso) = match u.speed {
        UsbSpeed::Full => (64, 64, 1023),
        UsbSpeed::High => (512, 1024, 1024),
    };
    assert_eq!(
        u.ep0_max_packet_size, 64,
        "{}: {}: EP0 max packet size must be 64",
        chip_name, p.name
    );
    assert_eq!(
        u.max_packet_size_control, 64,
        "{}: {}: control max packet size must be 64",
        chip_name, p.name
    );
    assert_eq!(
        u.max_packet_size_bulk, bulk,
        "{}: {}: bulk max packet size does not match {:?}",
        chip_name, p.name, u.speed
    );
    assert_eq!(
        u.max_packet_size_interrupt, interrupt,
        "{}: {}: interrupt max packet size does not match {:?}",
        chip_name, p.name, u.speed
    );
    assert_eq!(
        u.max_packet_size_iso, iso,
        "{}: {}: isochronous max packet size does not match {:?}",
        chip_name, p.name, u.speed
    );
    assert_eq!(
        u.in_endpoints, u.device_endpoints,
        "{}: {}: in_endpoints must match device_endpoints",
        chip_name, p.name
    );
    assert_eq!(
        u.out_endpoints, u.device_endpoints,
        "{}: {}: out_endpoints must match device_endpoints",
        chip_name, p.name
    );
    assert!(!u.phys.is_empty(), "{}: {}: no PHY described", chip_name, p.name);

    if u.double_buffer_types.is_empty() {
        assert_eq!(
            u.double_buffer_max_packet_size, 0,
            "{}: {}: double_buffer_max_packet_size set without any double-buffered type",
            chip_name, p.name
        );
    } else {
        assert!(
            matches!(u.kind, UsbKind::Pma),
            "{}: {}: only PMA cores advertise double buffering",
            chip_name,
            p.name
        );
        assert!(
            u.double_buffer_max_packet_size >= 64,
            "{}: {}: double_buffer_max_packet_size is too small",
            chip_name,
            p.name
        );
        assert!(
            u.double_buffer_types
                .iter()
                .all(|t| matches!(t, UsbEndpointType::Bulk | UsbEndpointType::Isochronous)),
            "{}: {}: only bulk and isochronous endpoints can be double-buffered",
            chip_name,
            p.name
        );
    }

    if u.phys.contains(&UsbPhy::Ulpi) {
        assert!(
            matches!(u.kind, UsbKind::Otg) && u.speed == UsbSpeed::High,
            "{}: {}: ULPI is only available on high-speed OTG cores",
            chip_name,
            p.name
        );
    }

    match u.kind {
        UsbKind::Otg => {
            let reg_kind = p.registers.as_ref().map(|r| r.kind.as_str());
            assert_eq!(
                reg_kind,
                Some("otg"),
                "{}: {}: Otg capabilities on a {:?} register block",
                chip_name,
                p.name,
                reg_kind
            );
            let ram = u.ram_words.expect("OTG descriptor needs ram_words");
            let tx = u.tx_fifo_count.expect("OTG descriptor needs tx_fifo_count");
            let min = u.tx_fifo_min_words.expect("OTG descriptor needs tx_fifo_min_words");
            assert!(
                u.ram_bytes.is_none(),
                "{}: {}: OTG descriptor must not set ram_bytes",
                chip_name,
                p.name
            );
            assert!(
                u.pma_granularity.is_none(),
                "{}: {}: OTG descriptor must not set pma_granularity",
                chip_name,
                p.name
            );
            assert!(
                u.rx_fifo_margin_words.is_some(),
                "{}: {}: OTG descriptor needs rx_fifo_margin_words",
                chip_name,
                p.name
            );
            assert!(
                u.dedicated_tx_fifo,
                "{}: {}: OTG device mode has dedicated TX FIFOs",
                chip_name, p.name
            );
            assert!(
                u.host_ptx_fifo,
                "{}: {}: OTG host mode has a separate periodic TX FIFO",
                chip_name, p.name
            );
            assert!(
                u.host_rx_fifo_margin_words > 0,
                "{}: {}: OTG host RX FIFO needs a non-zero margin",
                chip_name,
                p.name
            );
            assert!(
                tx <= u.device_endpoints,
                "{}: {}: tx_fifo_count > device_endpoints",
                chip_name,
                p.name
            );
            assert!(
                ram >= u16::from(tx) * min,
                "{}: {}: ram_words {} cannot hold {} TX FIFOs of {} words",
                chip_name,
                p.name,
                ram,
                tx,
                min
            );
        }
        UsbKind::Pma => {
            let reg_kind = p.registers.as_ref().map(|r| r.kind.as_str());
            assert_eq!(
                reg_kind,
                Some("usb"),
                "{}: {}: Pma capabilities on a {:?} register block",
                chip_name,
                p.name,
                reg_kind
            );
            let bytes = u.ram_bytes.expect("PMA descriptor needs ram_bytes");
            let gran = u.pma_granularity.expect("PMA descriptor needs pma_granularity");
            assert!(
                u.ram_words.is_none(),
                "{}: {}: PMA descriptor must not set ram_words",
                chip_name,
                p.name
            );
            assert!(
                u.tx_fifo_count.is_none(),
                "{}: {}: PMA descriptor must not set tx_fifo_count",
                chip_name,
                p.name
            );
            assert!(
                !u.dedicated_tx_fifo,
                "{}: {}: PMA core does not have dedicated TX FIFOs",
                chip_name, p.name
            );
            assert!(
                !u.host_ptx_fifo
                    && u.host_rx_fifo_margin_words == 0
                    && u.host_nptx_fifo_margin_words == 0
                    && u.host_ptx_fifo_margin_words == 0,
                "{}: {}: PMA core has no host FIFO partition",
                chip_name,
                p.name
            );
            assert!(
                !u.vbus_sensing && !u.id_pin,
                "{}: {}: PMA core has no VBUS/ID sensing",
                chip_name,
                p.name
            );
            assert!(
                gran.is_power_of_two(),
                "{}: {}: pma_granularity must be a power of two",
                chip_name,
                p.name
            );
            assert_eq!(
                bytes % u16::from(gran),
                0,
                "{}: {}: ram_bytes is not a multiple of the granularity",
                chip_name,
                p.name
            );
            if let Some(version) = usbram
                && let Some(expected) = usbram_bytes(version)
            {
                assert_eq!(
                    bytes, expected,
                    "{}: {}: ram_bytes does not match USBRAM version {version}",
                    chip_name, p.name
                );
            }
        }
    }
}

fn usbram_bytes(version: &str) -> Option<u16> {
    match version {
        "16x1_512" | "16x2_512" => Some(512),
        "16x2_1024" | "32_1024" => Some(1024),
        "32_2048" => Some(2048),
        _ => None,
    }
}

fn mapify<K: Eq + Hash, V>(iter: impl IntoIterator<Item = V>, f: impl Fn(&V) -> K) -> HashMap<K, V> {
    let mut res = HashMap::new();
    for v in iter {
        let k = f(&v);
        res.insert(k, v);
    }
    res
}
