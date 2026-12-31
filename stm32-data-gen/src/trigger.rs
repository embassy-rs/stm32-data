use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use stm32_data_serde::chip::core::peripheral::Trigger;

use crate::util::new_regex_set;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/triggers");

/// The trigger inputs of a peripheral, each with the list of sources it can select.
pub type TriggerInputs = BTreeMap<String, Vec<Trigger>>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TriggerRule {
    /// Regex matched against "mcu_name:peripheral".
    #[serde(rename = "match")]
    match_: String,
    triggers: TriggerInputs,
}

struct Rule {
    file: String,
    rule: TriggerRule,
    used: AtomicBool,
}

pub struct Triggers {
    set: regex::RegexSet,
    rules: Vec<Rule>,
}

impl Triggers {
    /// Load all the `data/triggers/*.yaml` files.
    pub fn new() -> Self {
        let mut paths: Vec<_> = std::fs::read_dir(DIR)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "yaml"))
            .collect();
        paths.sort();

        let mut rules = Vec::new();
        for path in paths {
            let file = Path::file_name(&path).unwrap().to_string_lossy().to_string();
            let data = std::fs::read(&path).unwrap();
            let parsed: Vec<TriggerRule> =
                serde_yaml::from_slice(&data).unwrap_or_else(|e| panic!("failed to parse data/triggers/{file}: {e}"));
            for mut rule in parsed {
                validate(&file, &rule);
                for sources in rule.triggers.values_mut() {
                    sources.sort();
                }
                rules.push(Rule {
                    file: file.clone(),
                    rule,
                    used: AtomicBool::new(false),
                });
            }
        }

        Self {
            set: new_regex_set(rules.iter().map(|r| &r.rule.match_)),
            rules,
        }
    }

    /// Get the trigger inputs of a peripheral, based on the MCU and peripheral name.
    ///
    /// At most one rule may match a peripheral: the order of the rules has no meaning.
    ///
    /// Parameters:
    /// - mcu_name: the full name of the MCU (e.g., "STM32WB55RG")
    /// - peripheral: the name of the peripheral (e.g., "USART1")
    pub fn peripheral_trigger_info(&self, mcu_name: &str, peripheral: &str) -> Option<&TriggerInputs> {
        let key = format!("{mcu_name}:{peripheral}");
        let matches: Vec<&Rule> = self.set.matches(&key).iter().map(|i| &self.rules[i]).collect();
        match matches[..] {
            [] => None,
            [rule] => {
                assert!(
                    !peripheral.contains("COMMON"),
                    "trigger: rule applied to common peripheral {key}"
                );
                rule.used.store(true, Ordering::Relaxed);
                Some(&rule.rule.triggers)
            }
            _ => {
                let matches: Vec<_> = matches.iter().map(|r| (&r.file, &r.rule.match_)).collect();
                panic!("trigger: {key} is matched by more than one rule: {matches:?}")
            }
        }
    }

    /// Panic if some rule hasn't matched any peripheral. Only makes sense after
    /// generating all chips.
    pub fn check_unused(&self) {
        let unused: Vec<_> = (self.rules.iter())
            .filter(|r| !r.used.load(Ordering::Relaxed))
            .map(|r| (&r.file, &r.rule.match_))
            .collect();
        assert!(
            unused.is_empty(),
            "trigger: rules that don't match any peripheral: {unused:?}"
        );
    }
}

fn validate(file: &str, rule: &TriggerRule) {
    let ctx = format!("data/triggers/{file}: rule {}", rule.match_);
    assert!(!rule.triggers.is_empty(), "{ctx}: no trigger inputs");

    for (input, triggers) in &rule.triggers {
        assert!(!triggers.is_empty(), "{ctx}: {input} is empty");

        let mut values = HashSet::new();
        let mut sources = HashSet::new();
        for Trigger { value, source } in triggers {
            assert!(values.insert(value), "{ctx}: {input} has value {value} twice");
            assert!(sources.insert(source), "{ctx}: {input} has source {source} twice");
            assert!(
                !source.is_empty()
                    && source
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'),
                "{ctx}: {input} has a malformed source name {source:?}"
            );

            // Every source must be classified for per-die trimming, so a new
            // source spelling fails loudly here instead of silently never being
            // trimmed.
            for source in alternatives(source) {
                assert!(
                    source_origin(source) != SourceOrigin::Unknown,
                    "{ctx}: unclassified source {source}, add it to source_origin() in stm32-data-gen/src/trigger.rs",
                );
            }
        }
    }
}

/// Split a `TIM3_OR_TIM8_TRGO` / `EXTI11_TRG_OR_TIM8_TRGO` source (one input, wired to either
/// source by something outside of the peripheral) into its alternatives.
///
/// When all of them share the signal name, only the last one has it (`TIM3`, `TIM8_TRGO`).
fn alternatives(source: &str) -> impl Iterator<Item = &str> {
    source.split("_OR_")
}

/// Where a trigger `source` originates from, for per-die trimming
/// (the rules keep the full RM column
/// for the whole line; the generator drops sources whose originating
/// peripheral is absent from the chip being generated).
#[derive(Debug, PartialEq, Eq)]
pub enum SourceOrigin<'a> {
    /// Not tied to a chip peripheral instance (system-level event such as
    /// `PVD` or `CORTEX_M4_LOCKUP`): never trimmed.
    System,
    /// Requires a peripheral whose name equals this (e.g. `TIM1_TRGO` -> `TIM1`).
    Exact(&'a str),
    /// Requires a peripheral whose name starts with this prefix (e.g.
    /// `HRTIM_ADC_TRG1` -> `HRTIM1`).
    Prefix(&'a str),
    /// Requires any one of these peripherals (`USB_SOF_SYNC`).
    AnyOf(&'a [&'a str]),
    /// Not recognized: `Triggers::new` rejects these.
    Unknown,
}

/// Classify a trigger `source` (a single one, see `alternatives`) for per-die trimming.
///
/// `head` is the token before the first `_` (or the whole source); the
/// numbered families (`TIM1_TRGO`, `LPTIM2_IN1`, `COMP3_OUT`,
/// `DFSDM1_BREAK0`, `ADC4_AWD1`) map to an exact peripheral name, families
/// whose sources omit the instance number (`HRTIM*`, `TAMP*`,
/// `LPTIMOUT`) map to a name prefix, and system-level events are never
/// tied to a peripheral.
pub fn source_origin(source: &str) -> SourceOrigin<'_> {
    // System-level events: not produced by any peripheral instance.
    const SYSTEM: &[&str] = &[
        "SOFTWARE",
        "EVENTOUT",
        "PVD",
        "LSI",
        "LSE",
        "MSI",
        "MCO",
        "MCO1",
        "MCO2",
        "NMI",
        "CSS",
        "HSE32_HSECSS",
        "HSE_DIV32",
        "HSI16_DIV256",
        "SRAM_PARITY_ERROR",
        "FLASH_ECC_ERROR",
        "CORTEX_M4_LOCKUP",
        "CORTEX_M33_LOCKUP",
    ];
    if SYSTEM.contains(&source) {
        return SourceOrigin::System;
    }

    match source {
        "USB_SOF_SYNC" => return SourceOrigin::AnyOf(&["USB", "USB_OTG_FS", "USB_OTG_HS"]),
        "LPTIMOUT" => return SourceOrigin::Prefix("LPTIM"),
        _ => {}
    }

    let head = source.split('_').next().unwrap_or(source);

    // Families whose sources name the instance: `TIM1_TRGO` -> `TIM1`.
    for family in [
        "TIM", "LPTIM", "COMP", "DFSDM", "ADC", "SAI", "USART", "LPUART", "SPI", "GPDMA", "LPDMA", "HPDMA", "HSP",
        "PLAY",
    ] {
        if let Some(rest) = head.strip_prefix(family)
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
        {
            return SourceOrigin::Exact(head);
        }
    }

    // Families whose sources omit the instance number.
    if head.starts_with("HRTIM") {
        return SourceOrigin::Prefix("HRTIM");
    }
    if head.starts_with("TAMP") {
        return SourceOrigin::Prefix("TAMP");
    }
    // Single-instance peripherals named as they are in the chip data.
    if ["LTDC", "DMA2D", "GPU2D", "GFXTIM", "JPEG", "DCMIPP"].contains(&head) {
        return SourceOrigin::Exact(head);
    }
    if head == "DSI" {
        return SourceOrigin::Exact("DSIHOST");
    }
    // EXTI lines are produced by the single EXTI block, not `EXTI11` etc.
    if head.starts_with("EXTI") {
        return SourceOrigin::Exact("EXTI");
    }
    if head == "RTC" {
        return SourceOrigin::Exact("RTC");
    }

    SourceOrigin::Unknown
}

/// Per-die trimming: whether a trigger `source` is usable on a die whose
/// peripheral set is `peripherals` (the names in the generated chip JSON).
pub fn source_available(source: &str, peripherals: &HashSet<String>) -> bool {
    let mut available = alternatives(source).map(|source| match source_origin(source) {
        SourceOrigin::System => true,
        SourceOrigin::Exact(name) => peripherals.contains(name),
        SourceOrigin::Prefix(prefix) => peripherals.iter().any(|p| p.starts_with(prefix)),
        SourceOrigin::AnyOf(names) => names.iter().any(|n| peripherals.contains(*n)),
        SourceOrigin::Unknown => unreachable!("rejected by validate()"),
    });

    let first = available.next().unwrap();
    assert!(
        available.all(|a| a == first),
        "trigger: only some of the alternatives of {source} exist, these chips need \
         their own rule in data/triggers with the plain source name"
    );
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(triggers: &Triggers, chip: &str, peripheral: &str, input: &str, source: &str) -> Option<u8> {
        let inputs = triggers.peripheral_trigger_info(chip, peripheral)?;
        inputs[input].iter().find(|t| t.source == source).map(|t| t.value)
    }

    #[test]
    fn c5_dac_tim6_trigger_selection() {
        let triggers = Triggers::new();
        for chip in ["STM32C531RC", "STM32C5A3ZG"] {
            assert_eq!(value(&triggers, chip, "DAC1", "CHX_TRG", "TIM6_TRGO"), Some(6));
        }
    }

    #[test]
    fn u5_gpdma1_triggers() {
        let triggers = Triggers::new();
        let trg = |chip, source| value(&triggers, chip, "GPDMA1", "TRG", source);

        for chip in ["STM32U585CI", "STM32U5A5ZJ", "STM32U535CB"] {
            assert_eq!(trg(chip, "EXTI6_TRG"), Some(6));
        }
        // TIM3/4/5_TRGO only on the U59x/5Ax and U5Fx/5Gx (RM0456 Table 139).
        assert_eq!(trg("STM32U585CI", "TIM3_TRGO"), None);
        assert_eq!(trg("STM32U535CB", "TIM3_TRGO"), None);
        assert_eq!(trg("STM32U5A5ZJ", "TIM3_TRGO"), Some(44));
        assert_eq!(trg("STM32U585CI", "DMA2D_TC"), Some(50));
    }

    #[test]
    fn test_wba_adc4_regular_triggers() {
        let triggers = Triggers::new();

        assert_eq!(
            value(&triggers, "STM32WBA65RI", "ADC4", "EXT_TRG", "TIM1_TRGO2"),
            Some(0)
        );
        // no injected channels
        let inputs = triggers.peripheral_trigger_info("STM32WBA65RI", "ADC4").unwrap();
        assert!(!inputs.contains_key("JEXT_TRG"));
    }

    #[test]
    fn test_source_origin_classification() {
        assert_eq!(source_origin("TIM1_TRGO"), SourceOrigin::Exact("TIM1"));
        assert_eq!(source_origin("TIM16_OC1"), SourceOrigin::Exact("TIM16"));
        assert_eq!(source_origin("TIM24_TRGO"), SourceOrigin::Exact("TIM24"));
        assert_eq!(source_origin("LPTIM2_IN1"), SourceOrigin::Exact("LPTIM2"));
        assert_eq!(source_origin("COMP7_OUT"), SourceOrigin::Exact("COMP7"));
        assert_eq!(source_origin("DFSDM2_BREAK2"), SourceOrigin::Exact("DFSDM2"));
        assert_eq!(source_origin("ADC4_AWD1"), SourceOrigin::Exact("ADC4"));
        assert_eq!(source_origin("USART1_TX"), SourceOrigin::Exact("USART1"));
        assert_eq!(source_origin("EXTI11_TRG"), SourceOrigin::Exact("EXTI"));
        assert_eq!(source_origin("RTC_WAKEUP"), SourceOrigin::Exact("RTC"));
        assert_eq!(source_origin("LPTIMOUT"), SourceOrigin::Prefix("LPTIM"));
        assert_eq!(source_origin("HRTIM_ADC_TRG1"), SourceOrigin::Prefix("HRTIM"));
        assert_eq!(source_origin("TAMP_TRG1"), SourceOrigin::Prefix("TAMP"));
        assert_eq!(source_origin("GPDMA2_CH0_TC"), SourceOrigin::Exact("GPDMA2"));
        assert_eq!(
            source_origin("USB_SOF_SYNC"),
            SourceOrigin::AnyOf(&["USB", "USB_OTG_FS", "USB_OTG_HS"])
        );
        assert_eq!(source_origin("PVD"), SourceOrigin::System);
        assert_eq!(source_origin("MSI"), SourceOrigin::System);
        assert_eq!(source_origin("CORTEX_M4_LOCKUP"), SourceOrigin::System);
        assert_eq!(source_origin("TIMX_BOGUS"), SourceOrigin::Unknown);
    }

    #[test]
    fn test_source_available_trims_missing_peripherals() {
        let peris: HashSet<String> = ["TIM1", "ADC1", "COMP1", "HRTIM1", "LPTIM1", "EXTI", "RTC"]
            .iter()
            .map(|s| s.to_string())
            .collect();

        assert!(source_available("TIM1_TRGO", &peris));
        assert!(!source_available("TIM8_TRGO", &peris));
        assert!(source_available("HRTIM_ADC_TRG1", &peris)); // prefix matches HRTIM1
        assert!(source_available("COMP1_OUT", &peris));
        assert!(!source_available("COMP2_OUT", &peris));
        assert!(source_available("EXTI11_TRG", &peris));
        assert!(source_available("PVD", &peris)); // system: always available

        assert!(source_available("EXTI11_TRG_OR_TIM1_TRGO", &peris));
        assert!(source_available("ADC1_OR_TIM1_TRGO", &peris));
        assert!(!source_available("TIM5_OR_TIM15_TRGO", &peris));

        let empty = HashSet::new();
        assert!(!source_available("TIM1_TRGO", &empty));
        assert!(source_available("CORTEX_M33_LOCKUP", &empty));
    }

    #[test]
    #[should_panic(expected = "only some of the alternatives")]
    fn test_source_available_partial_alternatives() {
        let peris: HashSet<String> = ["TIM3".to_string()].into();
        source_available("TIM3_OR_TIM8_TRGO", &peris);
    }

    #[test]
    fn test_wl_triggers() {
        let triggers = Triggers::new();
        for (peripheral, input, source, expected) in [
            ("TIM1", "ITR", "TIM2_TRGO", 1),
            ("TIM1", "ITR", "TIM17_OC1", 3),
            ("TIM1", "TI1", "COMP1_OUT", 1),
            ("TIM1", "BRK", "COMP1_OUT", 1),
            ("TIM1", "BRK", "COMP2_OUT", 2),
            ("TIM2", "ITR", "TIM1_TRGO", 0),
            ("TIM2", "TI4", "COMP1_OUT", 1),
            ("TIM2", "TI4", "COMP2_OUT", 2),
            ("TIM2", "TI4", "COMP1_OUT_OR_COMP2_OUT", 3),
            ("TIM16", "TI1", "LSI", 1),
            ("TIM16", "TI1", "LSE", 2),
            ("TIM16", "TI1", "RTC_WAKEUP", 3),
            ("TIM17", "TI1", "MSI", 1),
            ("TIM17", "TI1", "HSE_DIV32", 2),
            ("TIM17", "TI1", "MCO", 3),
            ("LPTIM1", "EXT_TRG", "RTC_ALRA_TRG", 1),
            ("LPTIM1", "EXT_TRG", "COMP1_OUT", 6),
            ("LPTIM1", "IN1", "COMP1_OUT", 1),
            ("LPTIM3", "EXT_TRG", "LPTIM1_TRGO", 1),
            ("LPTIM3", "EXT_TRG", "LPTIM2_TRGO", 2),
        ] {
            assert_eq!(
                value(&triggers, "STM32WLE5CC", peripheral, input, source),
                Some(expected),
                "{peripheral} {input} {source}"
            );
        }
        // The WL3 line is unrelated.
        assert!(triggers.peripheral_trigger_info("STM32WL33CC", "TIM2").is_none());
    }
}
