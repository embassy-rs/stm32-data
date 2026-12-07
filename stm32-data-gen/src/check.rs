use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use stm32_data_serde::Chip;
use stm32_data_serde::chip::core::peripheral::rcc::{KernelClock, Mux};
use stm32_data_serde::chip::{PowerMode, TempCalibration};

pub fn check(chip: &Chip) {
    if chip.power.is_none() {
        assert!(
            chip.name.starts_with("STM32MP1"),
            "{}: missing chip power descriptor in data/low_power.yaml",
            chip.name
        );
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

        // A serial peripheral or timer only keeps working in Stop on a kernel clock that runs (or is
        // started on demand) there, so it needs a kernel clock mux to select one.
        for p in &core.peripherals {
            let (Some(rcc), Some(regs)) = (&p.rcc, &p.registers) else {
                continue;
            };
            let Some(power) = &p.power else { continue };
            let has_mux = matches!(&rcc.kernel_clock, KernelClock::Mux(Mux { register: Some(_), .. }));
            assert!(
                power.active_deepest_mode == PowerMode::Sleep
                    || has_mux
                    || !matches!(regs.kind.as_str(), "usart" | "lpuart" | "i2c" | "spi" | "lptim"),
                "{}: {} works in {:?} per data/low_power.yaml, but has no kernel clock mux",
                chip.name,
                p.name,
                power.active_deepest_mode
            );
        }

        // Peripherals sharing an RCC enable bit must agree on their idle power-mode limit: embassy-stm32
        // refcounts it per enable bit.
        let mut by_enable: HashMap<(&str, &str), (&str, _)> = HashMap::new();
        for p in &core.peripherals {
            let Some(rcc) = &p.rcc else { continue };
            let key = (rcc.enable.register.as_str(), rcc.enable.field.as_str());
            if let Some((prev_name, prev)) = by_enable.get(&key) {
                assert_eq!(
                    *prev,
                    p.power.map(|p| p.idle_deepest_mode),
                    "{}: peripherals {} and {} share RCC enable {}.{} with conflicting idle power modes",
                    chip.name,
                    prev_name,
                    p.name,
                    key.0,
                    key.1
                );
            } else {
                by_enable.insert(key, (&p.name, p.power.map(|p| p.idle_deepest_mode)));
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

fn mapify<K: Eq + Hash, V>(iter: impl IntoIterator<Item = V>, f: impl Fn(&V) -> K) -> HashMap<K, V> {
    let mut res = HashMap::new();
    for v in iter {
        let k = f(&v);
        res.insert(k, v);
    }
    res
}
