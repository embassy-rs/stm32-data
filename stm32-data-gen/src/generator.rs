use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};

use gpio_af::pin_sort_key;
use lazy_regex::regex;
use log::warn;
#[cfg(feature = "rayon")]
use rayon::prelude::*;
use regex::Regex;
use stm32_data_serde::chip::core::peripheral::{Pin, Trigger};
use stm32_data_serde::chip::power::ModeKind;

use super::*;
use crate::chips::ChipGroup;
use crate::config;
use crate::ctx::GenCtx;
use crate::gpio_af::parse_signal_name;
use crate::normalize_peris::normalize_peri_name;
use crate::perimap::PerimapBlock;

#[derive(serde::Deserialize)]
struct ExtraMatches {
    family: Option<String>,
    chip: Option<String>,
}

#[derive(serde::Deserialize)]
struct PinCleanup {
    strip_suffix: String,
    exclude_peripherals: Vec<String>,
}

/// One hand-written overlay from `data/extra/*.yaml`.
#[derive(serde::Deserialize)]
pub struct Extra {
    matches: ExtraMatches,
    peripherals: Option<Vec<stm32_data_serde::chip::core::Peripheral>>,
    pin_cleanup: Option<PinCleanup>,
    /// Compiled form of `matches.chip`, filled in by [`load_extras`].
    #[serde(skip)]
    chip_re: Option<Regex>,
}

/// Load the hand-written peripheral overlays from `data/extra/*.yaml`.
pub fn load_extras() -> Vec<Extra> {
    let mut extras = Vec::new();
    for entry in std::fs::read_dir("data/extra").unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "yaml") {
            let data = std::fs::read(&path).unwrap();
            let mut extra: Extra =
                serde_yaml::from_slice(&data).unwrap_or_else(|e| panic!("Error parsing {:?}: {}", path, e));
            extra.chip_re =
                extra.matches.chip.as_deref().map(|c| {
                    Regex::new(&format!("^{c}$")).unwrap_or_else(|e| panic!("bad chip regex in {path:?}: {e}"))
                });
            extras.push(extra);
        }
    }
    extras
}

/// Write `build/data/chips/<chip>.json` for every chip in every group.
pub fn dump_all_chips(chip_groups: Vec<ChipGroup>, ctx: GenCtx<'_>) -> Result<(), anyhow::Error> {
    std::fs::create_dir_all("build/data/chips")?;

    let process = |group: ChipGroup| process_group(&ctx, group);

    #[cfg(feature = "rayon")]
    let result = chip_groups.into_par_iter().try_for_each(process);

    #[cfg(not(feature = "rayon"))]
    let result = chip_groups.into_iter().try_for_each(process);

    result
}

fn process_group(ctx: &GenCtx<'_>, group: ChipGroup) -> Result<(), anyhow::Error> {
    let GenCtx {
        headers, af, perimap, ..
    } = ctx;

    let chip_name = group.chip_names[0].clone();
    let rcc_kind = group.ips.values().find(|x| x.name == "RCC").unwrap().version.clone();
    let rcc_block = perimap
        .get(&format!("{chip_name}:RCC:{rcc_kind}"))
        .unwrap_or_else(|| panic!("could not get rcc for {} (kind: {})", chip_name, rcc_kind));
    let h = if let Some(h) = group.headers.iter().filter_map(|h| headers.get(h)).next() {
        h
    } else {
        match headers.get_for_chip(&chip_name) {
            Some(h) => h,
            None => {
                warn!("could not get header for {}, skipping", chip_name);
                return Ok(());
            }
        }
    };

    let chip_af = match &group.gpio_af {
        Some(gpio_af) => gpio_af,
        None => {
            let chip_af = &group.ips.values().find(|x| x.name == "GPIO").unwrap().version;
            let chip_af = chip_af.strip_suffix("_gpio_v1_0").unwrap_or_else(|| {
                panic!("unable to parse gpio version: {}", chip_af);
            });

            &chip_af.to_owned()
        }
    };

    let chip_af = af.0.get(chip_af);

    let cores: anyhow::Result<Vec<_>> = group
        .cores
        .iter()
        .map(|long_core_name| process_core(ctx, long_core_name, h, &chip_name, &group, rcc_block, chip_af))
        .collect();
    let cores = cores?;

    for chip_name in &group.chip_names {
        process_chip(ctx, chip_name, h, &group, &cores, &rcc_block.version)?;
    }

    Ok(())
}

fn process_core(
    ctx: &GenCtx<'_>,
    long_core_name: &str,
    h: &header::ParsedHeader,
    chip_name: &str,
    group: &ChipGroup,
    rcc_block: &PerimapBlock,
    chip_af: Option<&HashMap<String, Vec<stm32_data_serde::chip::core::peripheral::Pin>>>,
) -> anyhow::Result<stm32_data_serde::chip::Core> {
    let GenCtx {
        low_power,
        chip_interrupts,
        peripheral_to_clock,
        dma_channels,
        extras,
        usb,
        ..
    } = ctx;

    let core_name = create_short_core_name(long_core_name);
    let defines = h.get_defines(&core_name);

    let mut peripherals = create_peripherals_for_chip(ctx, chip_name, group, rcc_block, chip_af, defines);

    apply_extras(chip_name, group, extras, &mut peripherals);

    // Attach USB capabilities to every peripheral that has a USB register
    // block. `peripheral_usb` panics if no `data/usb.yaml` rule matches, so a
    // new chip cannot silently fall back to guessed values.
    for p in peripherals.values_mut() {
        if p.registers.as_ref().is_some_and(|r| r.kind == "usb" || r.kind == "otg") {
            let mut caps = usb.peripheral_usb(chip_name, &p.name);
            if let Some(caps) = &mut caps {
                crate::usb::apply_pin_capabilities(caps, &p.pins);
            }
            p.usb = caps;
        }
    }

    // Per-die trimming (data/triggers/CONVENTIONS.md): drop trigger sources
    // whose originating peripheral is absent from this die, so the generated
    // JSON never advertises a trigger that cannot fire.
    let present: HashSet<String> = peripherals.keys().cloned().collect();
    for p in peripherals.values_mut() {
        p.triggers.retain(|t| trigger::source_available(&t.source, &present));
    }

    for p in peripherals.values_mut().filter(|p| p.rcc.is_none()) {
        if let Some(mut rcc_info) = peripheral_to_clock.match_peri_clock(&rcc_block.version, &p.name) {
            rcc_info.low_power = low_power.peripheral_low_power(chip_name, &group.die, &p.name);
            p.rcc = Some(rcc_info);
        }
    }

    for p in peripherals.values_mut() {
        // sort and dedup pins, put the ones with AF number first, so we keep them
        p.pins.sort_by(|a, b| {
            (a.pin.as_str(), a.signal.as_str(), a.af.is_none()).cmp(&(
                b.pin.as_str(),
                b.signal.as_str(),
                b.af.is_none(),
            ))
        });
        p.pins.dedup_by(|a, b| a.pin == b.pin && a.signal == b.signal);
    }

    let mut peripherals: Vec<_> = peripherals.into_values().collect();
    peripherals.sort_by(|a, b| a.name.cmp(&b.name));

    let dmas = collect_dma_instances(group, dma_channels);
    let dma_channels = extract_relevant_dma_channels(&peripherals, &dmas, chip_name);
    associate_peripherals_dma_channels(&mut peripherals, dmas, &dma_channels);

    let mut pins: Vec<_> = group
        .pins
        .keys()
        .map(|x| x.replace("_C", ""))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|name| stm32_data_serde::chip::core::Pin { name })
        .collect();

    pins.sort_by_key(|p| pin_sort_key(&p.name));

    let mut core = stm32_data_serde::chip::Core {
        name: core_name.clone(),
        peripherals,
        nvic_priority_bits: None,
        interrupts: vec![],
        dma_channels,
        pins,
    };

    chip_interrupts.process(&mut core, chip_name, h, group)?;

    Ok(core)
}

/// Constructs a map of peripherals for a given chip.
///
/// This function processes the provided `group` and extracts relevant peripheral information
/// for the specified `chip_name`.
/// It fills in addresses from `headers`, registers from their YAML definitions via `PERIMAP`,
/// RCC configurations from `peripheral_to_clock` and `rcc_block`, and alternate function pins
/// from `chip_af`.
///
/// Returns a `HashMap` where each key is the name of a peripheral, and each value is a `Peripheral`
/// struct containing the peripheral's configuration details.
fn create_peripherals_for_chip(
    ctx: &GenCtx<'_>,
    chip_name: &str,
    group: &ChipGroup,
    rcc_block: &PerimapBlock,
    chip_af: Option<&HashMap<String, Vec<Pin>>>,
    defines: &header::Defines,
) -> HashMap<String, stm32_data_serde::chip::core::Peripheral> {
    let GenCtx {
        perimap,
        low_power,
        triggers,
        blocks,
        peripheral_to_clock,
        ..
    } = ctx;

    let peri_kinds = create_peripheral_map(chip_name, group, defines);
    let periph_pins = extract_pins_from_chip_group(group);
    let mut peripherals = HashMap::new();
    for (pname, pkind) in peri_kinds {
        // We cannot add this to FAKE peripherals because we need the pins
        if pname.starts_with("I2S") {
            continue;
        }

        let addr = resolve_peri_addr(chip_name, &pname, defines);
        let Some(address) = addr else { continue };

        let perimap_key = format!("{chip_name}:{pname}:{pkind}");
        let perimap = perimap.get(&perimap_key);
        let registers = perimap.map(|block| stm32_data_serde::chip::core::peripheral::Registers {
            kind: block.kind.clone(),
            version: block.version.clone(),
            block: block.block.clone(),
        });

        if let Some(registers) = &registers {
            let Some(blocks) = blocks.get(&format!("{}_{}", registers.kind, registers.version)) else {
                panic!("failed to get parsed {}_{} regisers", registers.kind, registers.version);
            };

            if !blocks.contains(&registers.block) {
                panic!(
                    "failed to get parsed block {} from {}_{} regisers",
                    registers.block, registers.kind, registers.version
                );
            };
        }

        // The comparators for the f0/f3/g0/g4/l0/u0 families use the same clock enable bit as SYSCFG
        let syscfg_for_comp = || {
            if (chip_name.starts_with("STM32F0")
                || chip_name.starts_with("STM32F3")
                || chip_name.starts_with("STM32G0")
                || chip_name.starts_with("STM32G4")
                || chip_name.starts_with("STM32L0")
                || chip_name.starts_with("STM32U0"))
                && pname.starts_with("COMP")
            {
                peripheral_to_clock
                    .match_peri_clock(&rcc_block.version, "SYSCFG")
                    .map(|mut rcc_info| {
                        rcc_info.reset = None;
                        rcc_info
                    })
            } else {
                None
            }
        };

        let rcc = if let Some(mut rcc_info) = peripheral_to_clock
            .match_peri_clock(&rcc_block.version, &pname)
            .or_else(syscfg_for_comp)
        {
            rcc_info.low_power = low_power.peripheral_low_power(chip_name, &group.die, &pname);
            Some(rcc_info)
        } else {
            None
        };

        let triggers = if let Some(triggers) = triggers.peripheral_trigger_info(chip_name, &pname) {
            triggers
                .iter()
                .map(|trigger| Trigger {
                    signal: trigger.signal.to_string(),
                    source: trigger.source.to_string(),
                })
                .collect()
        } else {
            Vec::new()
        };

        let mut pins = merge_afs_into_core_pins(chip_name, chip_af, &periph_pins, &pname);
        pins.append(&mut merge_i2s_into_spi_pins(chip_name, chip_af, &periph_pins, &pname));

        // The STM32F1 line selects pins through AFIO remap registers rather
        // than through per-pin alternate functions.
        let afio = if chip_name.starts_with("STM32F1") {
            afio_for(chip_name, &pname)
        } else {
            None
        };

        let p = stm32_data_serde::chip::core::Peripheral {
            name: pname.clone(),
            address,
            registers,
            rcc,
            usb: None,
            interrupts: Vec::new(),
            dma_channels: Vec::new(),
            dma_memory_regions: None,
            triggers,
            pins,
            afio,
        };

        peripherals.insert(p.name.clone(), p);
    }
    peripherals
}

/// Create a short core name from a long name.
///
/// Parse a string like "ARM Cortex-M4" or "ARM Cortex-M7 secure" and return a
/// string like "cm4" or "cm7s". The input string is expected to contain the
/// string "Cortex-M" followed by a number, optionally followed by the string
/// "+" or " secure".
///
/// FIXME: "secure" does not appear the XML files in that attribute.
fn create_short_core_name(d: &str) -> String {
    let m = regex!(r".*Cortex-(A|M)(\d+)(\+?)\s*(.*)").captures(d).unwrap();
    let cm = m.get(2).unwrap().as_str();
    let p = if m.get(3).unwrap().as_str() == "+" { "p" } else { "" };
    let s = if m.get(4).unwrap().as_str() == "secure" {
        "s"
    } else {
        ""
    };
    format!("cm{cm}{p}{s}")
}

/// Return a HashMap of peripheral names to their kind (name:version).
///
/// Some peripherals have different names in the xml files and the header files. We handle these cases here by
/// normalizing the peripheral names. The function needs to take care of the different cases where a peripheral is not
/// present in the xml files but is present in the header files, and vice versa.
fn create_peripheral_map(chip_name: &str, group: &ChipGroup, defines: &header::Defines) -> HashMap<String, String> {
    let mut peri_kinds = HashMap::new();
    for ip in group.ips.values() {
        let pname = normalize_peri_name(&ip.instance_name);
        let pkind = format!("{}:{}", ip.name, ip.version);
        let pkind = pkind.strip_suffix("_Cube").unwrap_or(&pkind);

        if config::PERIPHERALS.fake.iter().any(|f| f == pname) {
            continue;
        }

        peri_kinds.insert(pname.to_string(), pkind.to_string());
    }
    for pname in &config::PERIPHERALS.ghost {
        let pname: &str = pname;
        let normalized_pname = normalize_peri_name(pname);
        if normalized_pname == "DESIG" && !chip_name.starts_with("STM32WBA") {
            continue;
        }
        // The STM32C5 xml files only list RAMCFG_SRAM1/RAMCFG_SRAM2 (and not RAMCFG at all on most
        // lines), but the SVDs and headers define the RAMCFG block on every C5 chip. Other families
        // already get RAMCFG from their xml files, so only ghost it for C5.
        if normalized_pname == "RAMCFG" && !chip_name.starts_with("STM32C5") {
            continue;
        }
        // GTZC_MPCBB5 was added for the STM32H5E/F line. Some high-end U5 headers
        // also define it; those chips are intentionally left unchanged here
        // (adding it upstream would be a separate, independently-verified fix).
        if normalized_pname == "GTZC_MPCBB5"
            && !(chip_name.starts_with("STM32H5E") || chip_name.starts_with("STM32H5F"))
        {
            continue;
        }
        if let Entry::Vacant(entry) = peri_kinds.entry(normalized_pname.to_string())
            && resolve_peri_addr(chip_name, normalized_pname, defines).is_some()
        {
            entry.insert("unknown".to_string());
        }
    }
    if peri_kinds.contains_key("BDMA1") {
        peri_kinds.remove("BDMA");
    }
    let fdcans = peri_kinds
        .keys()
        .filter_map(|pname| {
            regex!(r"^FDCAN(?P<idx>[0-9]+)$")
                .captures(pname)
                .map(|cap| cap["idx"].to_string())
        })
        .collect::<Vec<_>>();

    // The STM32H7S / STM32H7R use the FDCAN v1 peripheral instead of the one used in the rest of the H7 family.
    let h7_non_rs_re = regex!(r"STM32H7[0-9AB].*");
    let n6 = regex!(r"STM32N6.*");

    if !fdcans.is_empty() {
        if h7_non_rs_re.is_match(chip_name) || n6.is_match(chip_name) {
            // H7 and N6 have one message RAM shared between FDCANs
            peri_kinds
                .entry("FDCANRAM".to_string())
                .or_insert("unknown".to_string());
        } else {
            // Other chips with FDCANs have separate message RAM per module
            for fdcan in fdcans {
                peri_kinds
                    .entry(format!("FDCANRAM{}", fdcan))
                    .or_insert("unknown".to_string());
            }
        }
    }
    peri_kinds
}

/// Get pins for each peripheral based on the chip xmls.
///
/// It's not the full info we would want (stuff like AFIO info which comes from
/// the GPIO xml), but we actually need to use it because of the F1 line
/// which doesn't include non-remappable peripherals in the GPIO xml and some
/// weird edge cases like STM32F030C6 (see [merge_periph_pins_info]).
///
/// The function returns a HashMap of peripheral name to Vec of Pins.
/// The Pins only contain the pin and signal name, and no AF information
/// (because we don't have it here).
/// The Vec of Pins is sorted by pin name and deduplicated.
fn extract_pins_from_chip_group(group: &ChipGroup) -> HashMap<String, Vec<Pin>> {
    let mut periph_pins = HashMap::<_, Vec<_>>::new();
    for (pin_name, pin) in &group.pins {
        for signal in &pin.signals {
            let signal = &signal.name;
            // TODO: What are those signals (well, GPIO is clear) Which peripheral do they belong to?
            if ["GPIO", "AUDIOCLK", "VDDTCXO"].contains(&signal.as_str()) || signal.contains("EXTI") {
                continue;
            }
            let Some((signal_peri, signal_name)) = parse_signal_name(signal) else {
                continue;
            };
            periph_pins.entry(signal_peri.to_string()).or_default().push(
                stm32_data_serde::chip::core::peripheral::Pin {
                    pin: pin_name.clone(),
                    signal: signal_name.to_string(),
                    af: None,
                },
            );
        }
    }
    for pins in periph_pins.values_mut() {
        // `pin_sort_key` runs a regex, so cache it instead of recomputing it for
        // every comparison.
        pins.sort_by_cached_key(|p| pin_sort_key(&p.pin));
        pins.dedup();
    }
    periph_pins
}

/// Merge core xml info with GPIO xml info for the given peripheral.
///
/// The GPIO XMLs contain information about AFs for each pin, but the Core XMLs do not.
/// The core XMLs, on the other hand, contain information about available signals on each pin,
/// which the GPIO XMLs do not.
///
/// This function takes the core pins from `periph_pins` and the AFs from `chip_af`
/// for the peripheral `pname`, merges the two using [merge_periph_pins_info] and returns
/// the combined `Pin`s.
fn merge_afs_into_core_pins(
    chip_name: &str,
    chip_af: Option<&HashMap<String, Vec<Pin>>>,
    periph_pins: &HashMap<String, Vec<Pin>>,
    pname: &String,
) -> Vec<Pin> {
    if let Some(pins) = periph_pins.get(pname) {
        let mut pins = pins.clone();
        if let Some(af_pins) = chip_af.and_then(|x| x.get(pname)) {
            merge_periph_pins_info(chip_name, pname, &mut pins, af_pins.as_slice());
        }
        return pins;
    }
    Vec::new()
}

/// Merge I2Sx pins into SPIx pins.
///
/// SPIx peripherals have I2Sx pins which are not explicitly listed in the peripheral's pins.
/// This function merges the I2Sx pins from `chip_af` into the SPIx pins of `periph_pins`,
/// with a prefix "I2S_". If the peripheral `pname` does not start with "SPI", it returns imediately.
fn merge_i2s_into_spi_pins(
    chip_name: &str,
    chip_af: Option<&HashMap<String, Vec<Pin>>>,
    periph_pins: &HashMap<String, Vec<Pin>>,
    pname: &str,
) -> Vec<Pin> {
    if !pname.starts_with("SPI") {
        return Vec::new();
    }
    let i2s_name = "I2S".to_owned() + pname.trim_start_matches("SPI");
    // Do we have I2Sx pins in the peripheral pins and I2Sx AFs in the chip?
    if let Some(i2s_pins) = periph_pins.get(&i2s_name) {
        let mut i2s_pins = i2s_pins.clone();
        if let Some(af_pins) = chip_af.and_then(|x| x.get(&i2s_name)) {
            merge_periph_pins_info(chip_name, &i2s_name, &mut i2s_pins, af_pins.as_slice());
        }
        for p in &mut i2s_pins {
            p.signal = "I2S_".to_owned() + &p.signal;
        }
        return i2s_pins;
    }
    Vec::new()
}

/// Merge AF information from GPIO file into peripheral pins.
///
/// `core_pins` is modified in-place and updated with AF information from `af_pins`.
/// Also does some chip-specific adjustments, so we need `chip_name` and `periph_name`.
fn merge_periph_pins_info(
    chip_name: &str,
    periph_name: &str,
    core_pins: &mut [stm32_data_serde::chip::core::peripheral::Pin],
    af_pins: &[stm32_data_serde::chip::core::peripheral::Pin],
) {
    // convert to hashmap
    let af_pins: HashMap<(&str, &str), Option<u8>> = af_pins
        .iter()
        .map(|v| ((v.pin.as_str(), v.signal.as_str()), v.af))
        .collect();

    for pin in &mut core_pins[..] {
        let af = af_pins.get(&(&pin.pin, &pin.signal)).copied().flatten();

        // try to look for a signal with another name
        let af = af.or_else(|| {
            if pin.signal == "CTS" {
                // for some godforsaken reason UART4's and UART5's CTS are called CTS_NSS in the GPIO xml
                // so try to match with these
                af_pins.get(&(pin.pin.as_str(), "CTS_NSS")).copied().flatten()
            } else if chip_name.starts_with("STM32F0") && periph_name == "I2C1" {
                // it appears that for __some__ STM32 MCUs there is no AFIO specified in GPIO file
                // (notably - STM32F030C6 with it's I2C1 on PF6 and PF7)
                // but the peripheral can actually be mapped to different pins
                // this breaks embassy's model, so we pretend that it's AF 0
                // Reference Manual states that there's no GPIOF_AFR register
                // but according to Cube-generated core it's OK to write to AFIO reg, it seems to be ignored
                // TODO: are there any more signals that have this "feature"
                Some(0)
            } else {
                None
            }
        });

        if let Some(af) = af {
            pin.af = Some(af);
        }
    }

    // apply some renames
    if chip_name.starts_with("STM32C0") || chip_name.starts_with("STM32G0") {
        for pin in &mut core_pins[..] {
            if pin.signal == "MCO" {
                pin.signal = "MCO_1".to_string()
            }
        }
    }

    if chip_name.starts_with("STM32U0") || chip_name.starts_with("STM32U3") {
        for pin in &mut core_pins[..] {
            if pin.signal == "MCO2" {
                pin.signal = "MCO_2".to_string()
            }
        }
    }

    // Rename QUADSPI_NCS for the STM32L* family to QUADSPI_BK1_NCS
    if periph_name == "QUADSPI" {
        for pin in &mut core_pins[..] {
            if pin.signal == "NCS" {
                pin.signal = "BK1_NCS".to_string();
            }
        }
    }
}

fn resolve_peri_addr(chip_name: &str, pname: &str, defines: &header::Defines) -> Option<u32> {
    if pname == "COMP2" && chip_name.starts_with("STM32L1") {
        // The STM32L1 headers define COMP2 as `(COMP_BASE + 1)` solely as a software
        // handle sentinel; COMP1 and COMP2 share a single 32-bit COMP_CSR register at COMP_BASE.
        return defines.get_peri_addr("COMP");
    }

    if pname == "VREFINTCAL"
        && chip_name.starts_with("STM32WBA")
        && let Some(package_base) = defines.get_peri_addr("DESIG")
    {
        // The VREFINTCAL address is located at an offset of 0x2A5 from the DESIG base address
        // on STM32WBA devices (RM0493/RM0515/RM0521 give 0x0BF907A5/0x0BFA07A5/0x0BF8D7A5,
        // matching stm32wbaxx_ll_adc.h VREFINT_CAL_ADDR; DESIG base is ...0500).
        return package_base.checked_add(0x2A5);
    }

    if pname == "ADC12_COMMON" && chip_name.starts_with("STM32U5") {
        // The headers define ADC12_COMMON_BASE as the address of the CCR register (ADC1 + 0x308),
        // because the header's ADC_Common_TypeDef only models the ADC4 common block. The ADC12
        // common block starts at ADC1 + 0x300 (RM0456: 0x4202 8000 - 0x4202 83FF ADC12).
        return Some(0x42028300);
    }

    if let Some(cap) = regex!(r"^FDCANRAM(?P<idx>[0-9]+)$").captures(pname) {
        defines.get_peri_addr("FDCANRAM").map(|addr| {
            if regex!(r"STM32H7[0-9AB].*").is_match(chip_name) {
                addr
            } else {
                let idx = cap["idx"].parse::<u32>().unwrap();
                // FIXME: this offset should not be hardcoded, but I think
                // it appears in no data sources (only in RMs)
                addr + (idx - 1) * 0x350
            }
        })
    } else {
        defines.get_peri_addr(pname)
    }
}

/// Build the STM32F1 `AFIO` remap entry for a peripheral, if it has one.
///
/// The STM32F1 line has no per-pin alternate-function selection: the `AFIO`
/// remap field for a peripheral chooses between whole groups of pins. Those
/// groups are described in `data/afio.yaml`.
fn afio_for(chip_name: &str, pname: &str) -> Option<stm32_data_serde::chip::core::peripheral::Afio> {
    let peripheral = if pname == "CAN" {
        "CAN1".to_string()
    } else {
        pname.replace("I2S", "SPI")
    };

    fn to_values(entries: &[config::AfioValue]) -> Vec<stm32_data_serde::chip::core::peripheral::AfioValue> {
        entries
            .iter()
            .map(|v| stm32_data_serde::chip::core::peripheral::AfioValue {
                value: v.value,
                pins: v.pins.clone(),
            })
            .collect()
    }

    // `MAPR` wins; `MAPR2` is only consulted for peripherals that have no
    // `MAPR` entry, using the first group whose `chips` regex matches.
    let (register, values) = match config::AFIO.mapr.get(&peripheral) {
        Some(entries) if !entries.is_empty() => ("MAPR", to_values(entries)),
        _ => {
            let entries = config::AFIO
                .mapr2
                .iter()
                .find(|(re, _)| re.is_match(chip_name))
                .and_then(|(_, entries)| entries.get(&peripheral))?;
            ("MAPR2", to_values(entries))
        }
    };

    Some(stm32_data_serde::chip::core::peripheral::Afio {
        register: register.to_string(),
        field: format!("{peripheral}_REMAP"),
        values,
    })
}

/// Merge YAML overlays into the peripheral map for the current chip.
///
/// Iterates all loaded extras and applies those whose `matches` field matches the current chip.
/// An extra matches if all specified conditions hold:
/// - `matches.family`: exact match against `group.family`
/// - `matches.chip`: regex match against `chip_name`
///
/// Each matching extra may contain:
/// - `peripherals`: extra or corrective peripheral entries
/// - `pin_cleanup`: rules to modify pin names
fn apply_extras(
    chip_name: &str,
    group: &ChipGroup,
    extras: &[Extra],
    peripherals: &mut HashMap<String, stm32_data_serde::chip::core::Peripheral>,
) {
    for extra in extras {
        let family_matches = extra.matches.family.as_ref().is_none_or(|f| f == &group.family);
        let chip_matches = extra.chip_re.as_ref().is_none_or(|c| c.is_match(chip_name));
        if !family_matches || !chip_matches {
            continue;
        }

        // merge extra peripherals
        if let Some(extras) = &extra.peripherals {
            for extra_periph in extras {
                let mut extra_periph = extra_periph.clone();
                let Some(generated_periph) = peripherals.get_mut(&extra_periph.name) else {
                    if extra_periph.address != 0 || extra_periph.rcc.is_some() {
                        // filter out pins that may not exist in this package.
                        extra_periph.pins.retain(|p| group.pins.contains_key(&p.pin));

                        // Insert real peripherals by address. Zero-address entries are
                        // allowed when they only carry rcc metadata (I2S clock carriers).
                        peripherals.insert(extra_periph.name.clone(), extra_periph);
                    }
                    continue;
                };

                // Merge in extra's registers if the generated peripheral doesn't have any.
                if extra_periph.registers.is_some() && generated_periph.registers.is_none() {
                    generated_periph.registers = extra_periph.registers
                }

                // DMA channels do not exist in generated periph at this point
                generated_periph.dma_channels = extra_periph.dma_channels;

                if !extra_periph.pins.is_empty() {
                    let signals: HashMap<String, String> = extra_periph
                        .pins
                        .iter()
                        .map(|p| (p.pin.clone(), p.signal.clone()))
                        .collect();

                    // filter out pins that may not exist in this package.
                    extra_periph.pins.retain(|p| group.pins.contains_key(&p.pin));

                    // Modify the generated peripheral
                    let mut pins: Vec<Pin> = extra_periph.pins.clone();
                    let mut other_pins: Vec<Pin> = generated_periph
                        .pins
                        .iter()
                        .filter_map(|p| {
                            Some(Pin {
                                pin: p.pin.clone(),
                                signal: signals.get(&p.signal)?.clone(),
                                af: p.af,
                            })
                        })
                        .collect();

                    pins.append(&mut other_pins);
                    pins.append(&mut generated_periph.pins);
                    pins.sort_by(|a, b| (a.pin.as_str(), a.signal.as_str()).cmp(&(b.pin.as_str(), b.signal.as_str())));
                    pins.dedup_by(|a, b| a.pin == b.pin && a.signal == b.signal);

                    generated_periph.pins = pins;
                }
            }
        }

        // apply pin_cleanup rules
        if let Some(clean) = &extra.pin_cleanup {
            for (name, peri) in peripherals.iter_mut() {
                // skip excluded peripherals
                if clean.exclude_peripherals.iter().any(|ex| name.starts_with(ex)) {
                    continue;
                }
                for pin in &mut peri.pins {
                    if let Some(stripped) = pin.pin.strip_suffix(&clean.strip_suffix) {
                        pin.pin = stripped.to_string();
                    }
                }
            }
        }
    }
}

/// Collect and sort all DMA IP instances available on the current chip.
///
/// Iterates over the parsed MCU IP definitions (`group.ips`), matching each IP’s `version`
/// and `instance_name` against the pre-built `dma_channels` map.
/// Searches first by the DMA name (e.g. "BDMA"), then by the DMA name and instance
/// (e.g. "STM32H7RS_dma3_Cube:GPDMA1"). Returns a `Vec<(ip_name, instance_name, ChipDma)>`.
fn collect_dma_instances<'a>(
    group: &ChipGroup,
    dma_channels: &'a dma::DmaChannels,
) -> Vec<(String, String, &'a dma::ChipDma)> {
    // Collect DMA versions in the chip
    let mut dmas: Vec<_> = group
        .ips
        .values()
        .filter_map(|ip| {
            let version = &ip.version;
            let instance = &ip.instance_name;
            dma_channels
                .0
                .get(version)
                .or_else(|| dma_channels.0.get(&format!("{version}:{instance}")))
                .map(|dma| (ip.name.clone(), instance.clone(), dma))
        })
        .collect();
    dmas.sort_by_cached_key(|(name, instance, _)| {
        (
            match name.as_str() {
                "DMA" => 1,
                "BDMA" => 2,
                "BDMA1" => 3,
                "BDMA2" => 4,
                "GPDMA" => 5,
                "HPDMA" => 6,
                "MDMA" => 7,
                _ => 0,
            },
            instance.clone(),
        )
    });
    dmas
}

/// Filters and returns a list of DMA channels for the current chip.
///
/// It takes the DMA instances from `dmas`, which also occur in `peripherals`.
/// Of these, only the first channels corresponding to the number of channels
/// in this chip family are then saved.
///
/// E.g. on an STM32F030CC (IP version “STM32F091_dma_v1_1”), DMA2 is removed because
/// only DMA1 exists; on an STM32G431CB only the first 6 channels of each DMA block
/// are kept per the hardware limit.
///
/// It returns `Vec<DmaChannels>` with the valid DMA channel definitions that
/// can actually be used on this specific device.
fn extract_relevant_dma_channels(
    peripherals: &[stm32_data_serde::chip::core::Peripheral],
    dmas: &[(String, String, &dma::ChipDma)],
    chip_name: &str,
) -> Vec<stm32_data_serde::chip::core::DmaChannels> {
    // The dma_channels[xx] is generic for multiple chips. The current chip may have less DMAs,
    // so we have to filter it.
    let have_peris: HashSet<_> = peripherals.iter().map(|p| p.name.clone()).collect();

    dmas.iter()
        .flat_map(|(_, _, dma)| &dma.channels)
        .filter(|ch| have_peris.contains(&ch.dma))
        .filter(|ch| {
            config::DMA_CHANNEL_COUNTS
                .get(&format!("{}:{}", chip_name, ch.dma))
                .next()
                .map_or_else(|| true, |&v| usize::from(ch.channel) < v)
        })
        .cloned()
        .collect::<Vec<_>>()
}

/// Associates each peripheral with its available DMA channels.
///
/// This is done by retrieving its mappings from `dmas`, filtering out
/// channels not present in `dma_channels`, sorting them, and assigning
/// the sorted list to the peripheral’s `dma_channels` field.
///
/// This determines which DMA channels can be used for data transfers for each peripheral.
/// Modifies each `Peripheral` in-place, setting `peripheral.dma_channels`.
fn associate_peripherals_dma_channels(
    peripherals: &mut Vec<stm32_data_serde::chip::core::Peripheral>,
    dmas: Vec<(String, String, &dma::ChipDma)>,
    dma_channels: &[stm32_data_serde::chip::core::DmaChannels],
) {
    let have_chs: HashSet<_> = dma_channels.iter().map(|ch| ch.name.clone()).collect();

    // Process peripheral - DMA channel associations
    for p in peripherals {
        let mut chs = Vec::new();
        for (_, _, dma) in &dmas {
            if let Some(peri_chs) = dma.peripherals.get(&p.name) {
                chs.extend(
                    peri_chs
                        .iter()
                        .filter(|ch| match &ch.channel {
                            None => true,
                            Some(channel) => have_chs.contains(channel),
                        })
                        .cloned(),
                );
            }
        }
        chs.sort_by(|a, b| {
            (a.channel.as_ref(), a.dmamux.as_ref(), a.request).cmp(&(b.channel.as_ref(), b.dmamux.as_ref(), b.request))
        });
        p.dma_channels.append(&mut chs);
    }
}

/// Stamp the `dma_access` entries of `data/memory.yaml` onto the chip's DMA
/// controllers.
///
/// Each entry maps a DMA controller instance to the memory regions it is
/// allowed to access; the regions themselves are validated against the chip's
/// memory map in [`crate::check::check`]. An entry naming a controller the
/// chip does not have is a config error, so panic instead of silently
/// ignoring it.
fn apply_dma_access(
    chip_name: &str,
    access: &HashMap<String, Vec<String>>,
    cores: &mut [stm32_data_serde::chip::Core],
) {
    let mut applied: HashSet<&str> = HashSet::new();
    for core in cores.iter_mut() {
        let instances: HashSet<&str> = core.dma_channels.iter().map(|ch| ch.dma.as_str()).collect();
        for (instance, regions) in access {
            if !instances.contains(instance.as_str()) {
                continue;
            }
            let peri = core
                .peripherals
                .iter_mut()
                .find(|p| p.name == *instance)
                .unwrap_or_else(|| panic!("{chip_name}: {instance} has DMA channels but no peripheral entry"));
            peri.dma_memory_regions = Some(regions.clone());
            applied.insert(instance);
        }
    }
    for instance in access.keys() {
        assert!(
            applied.contains(instance.as_str()),
            "{chip_name}: dma_access in data/memory.yaml names {instance}, which is not a DMA controller of this chip"
        );
    }
}

fn process_chip(
    ctx: &GenCtx<'_>,
    chip_name: &str,
    _h: &header::ParsedHeader,
    group: &ChipGroup,
    cores: &[stm32_data_serde::chip::Core],
    rcc_version: &str,
) -> Result<(), anyhow::Error> {
    let GenCtx {
        chips,
        chip_memories,
        adc_calibrations,
        docs,
        low_power,
        peripheral_to_clock,
        ..
    } = ctx;

    let chip = chips.get(chip_name).unwrap();
    let docs = docs.documents_for(chip_name);
    let stopwuck = peripheral_to_clock.has_stopwuck(rcc_version);
    let power = low_power.chip_power(chip_name, stopwuck);
    let mut cores = cores.to_vec();
    if let Some(access) = chip_memories.dma_access(chip_name) {
        apply_dma_access(chip_name, access, &mut cores);
    }
    if let Some(power) = &power {
        // The per-peripheral table still uses numbered depth classes, so map
        // the real mode names onto them here. Family-specific handling belongs
        // in embassy-stm32, not in the intersection with peripheral caps.
        let mut supported = stm32_data_serde::chip::core::peripheral::rcc::StopModes::default();
        for mode in &power.modes {
            match mode.kind {
                ModeKind::Stop0 | ModeKind::StopMr | ModeKind::Stop => supported.stop0 = true,
                ModeKind::Stop1 | ModeKind::StopLp | ModeKind::Deepstop => supported.stop1 = true,
                ModeKind::Stop2 | ModeKind::UltraDeepstop => supported.stop2 = true,
                ModeKind::Stop3 => supported.stop3 = true,
            }
        }
        for core in &mut cores {
            for p in &mut core.peripherals {
                if let Some(rcc) = &mut p.rcc {
                    rcc.low_power.modes.stop0 &= supported.stop0;
                    rcc.low_power.modes.stop1 &= supported.stop1;
                    rcc.low_power.modes.stop2 &= supported.stop2;
                    rcc.low_power.modes.stop3 &= supported.stop3;
                }
            }
        }
    }
    let chip = stm32_data_serde::Chip {
        name: chip_name.to_string(),
        family: group.family.clone(),
        line: group.line.clone(),
        die: group.die.clone(),
        device_id: u16::from_str_radix(&group.die[3..], 16).unwrap(),
        packages: chip.packages.clone(),
        memory: chip_memories.get(chip_name),
        docs,
        adc_calibration: adc_calibrations.get(chip_name),
        cores,
        power,
    };

    crate::check::check(&chip);

    let dump = serde_json::to_string_pretty(&chip)?;
    std::fs::write(format!("build/data/chips/{chip_name}.json"), dump)?;
    Ok(())
}
