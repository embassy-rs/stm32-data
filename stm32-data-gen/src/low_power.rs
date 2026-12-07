use stm32_data_serde::chip::core::peripheral;
use stm32_data_serde::chip::{Power, PowerMode};

use crate::config;
use crate::util::new_regex_map;

/// Chip power modes and per-peripheral power-mode limits, from `data/low_power.yaml`.
pub struct ChipLowPower {
    /// Chip name -> power descriptor (first match wins). `None` for chips out of scope.
    chips: regex_map::RegexMap<Option<config::ChipPowerSpec>>,
    /// `{chip}:{peripheral}` -> deepest mode in which the peripheral keeps working (first match wins).
    peripherals: regex_map::RegexMap<PowerMode>,
}

/// A chip's resolved power descriptor.
struct ChipSpec {
    /// `Sleep` followed by the chip's Stop modes, shallowest first.
    modes: Vec<PowerMode>,
    /// Default `idle_deepest_mode` for peripherals.
    idle: PowerMode,
}

impl ChipSpec {
    fn depth(&self, chip: &str, mode: PowerMode) -> usize {
        self.modes
            .iter()
            .position(|&m| m == mode)
            .unwrap_or_else(|| panic!("{chip}: {mode:?} is not one of the chip's power modes {:?}", self.modes))
    }
}

impl ChipLowPower {
    pub fn new() -> Self {
        Self {
            chips: new_regex_map(
                config::LOW_POWER
                    .chips
                    .iter()
                    .map(|rule| (rule.pattern.as_str(), rule.power.clone())),
            ),
            peripherals: new_regex_map(
                config::LOW_POWER
                    .peripherals
                    .iter()
                    .map(|rule| (rule.pattern.as_str(), rule.active_deepest_mode)),
            ),
        }
    }

    fn chip_spec(&self, chip: &str) -> Option<ChipSpec> {
        let spec = self
            .chips
            .get(chip)
            .next()
            .unwrap_or_else(|| panic!("no chip low-power rule matched {chip}"))
            .as_ref()?;

        assert!(!spec.modes.is_empty(), "{chip}: no Stop modes listed");
        assert!(
            !spec.modes.contains(&PowerMode::Sleep),
            "{chip}: Sleep is implied, don't list it"
        );
        let mut modes = vec![PowerMode::Sleep];
        modes.extend(&spec.modes);

        let res = ChipSpec {
            idle: spec.idle_deepest_mode.unwrap_or(*modes.last().unwrap()),
            modes,
        };
        res.depth(chip, res.idle);
        Some(res)
    }

    pub(crate) fn chip_power(&self, chip: &str) -> Option<Power> {
        self.chip_spec(chip).map(|spec| Power { modes: spec.modes })
    }

    /// Only for chips that have a power descriptor.
    pub(crate) fn peripheral_power(&self, chip: &str, peripheral: &str) -> peripheral::Power {
        let spec = self.chip_spec(chip).unwrap();
        let active = self
            .peripherals
            .get(&format!("{chip}:{peripheral}"))
            .next()
            .copied()
            .unwrap_or(PowerMode::Sleep);

        // A peripheral that keeps working in a mode also keeps its registers there.
        let idle = if spec.depth(chip, active) > spec.depth(chip, spec.idle) {
            active
        } else {
            spec.idle
        };

        peripheral::Power {
            active_deepest_mode: active,
            idle_deepest_mode: idle,
        }
    }
}

#[cfg(test)]
mod tests {
    use stm32_data_serde::chip::PowerMode::{self, *};

    use super::*;

    #[test]
    fn test_low_power() {
        crate::util::chdir_repo_root();

        let lp = ChipLowPower::new();
        let modes = |chip: &str| -> Vec<PowerMode> { lp.chip_power(chip).unwrap().modes };
        let peri = |chip: &str, peri: &str| -> (PowerMode, PowerMode) {
            let p = lp.peripheral_power(chip, peri);
            (p.idle_deepest_mode, p.active_deepest_mode)
        };

        assert_eq!(modes("STM32F407VG"), vec![Sleep, StopMr, StopLp]);
        assert_eq!(modes("STM32L052R8"), vec![Sleep, StopMr, StopLp]);
        assert_eq!(modes("STM32G474RE"), vec![Sleep, Stop0, Stop1]);
        assert_eq!(modes("STM32L476RG"), vec![Sleep, Stop0, Stop1, Stop2]);
        // Stop 3 lets the I/Os float, so it is left out.
        assert_eq!(modes("STM32U585AI"), vec![Sleep, Stop0, Stop1, Stop2]);
        assert_eq!(modes("STM32WBA55CG"), vec![Sleep, Stop0, Stop1]);
        assert_eq!(modes("STM32WBA65RI"), vec![Sleep, Stop0, Stop1, Stop2]);
        assert_eq!(modes("STM32WB55RG"), vec![Sleep, Stop0, Stop1, Stop2]);
        assert_eq!(modes("STM32WB15CC"), vec![Sleep, Stop0, Stop1]);
        assert_eq!(modes("STM32H563ZI"), vec![Sleep, Stop]);
        assert_eq!(modes("STM32C031C6"), vec![Sleep, Stop]);
        assert!(lp.chip_power("STM32MP157C").is_none());

        // Chips without a partial power-down: idle peripherals allow the deepest mode.
        assert_eq!(peri("STM32F407VG", "USART1"), (StopLp, Sleep));
        assert_eq!(peri("STM32F407VG", "LPTIM1"), (StopLp, StopLp));
        // Stop 2 needs the peripherals that can't run in it disabled.
        assert_eq!(peri("STM32L476RG", "USART1"), (Stop1, Stop1));
        assert_eq!(peri("STM32L476RG", "LPUART1"), (Stop2, Stop2));
        assert_eq!(peri("STM32L476RG", "TIM2"), (Stop1, Sleep));
        assert_eq!(peri("STM32L476RG", "RTC"), (Stop2, Stop2));
        assert_eq!(peri("STM32U585AI", "SPI3"), (Stop2, Stop2));
        assert_eq!(peri("STM32U385RG", "SPI3"), (Stop1, Stop1));
        assert_eq!(peri("STM32WBA65RI", "LPUART1"), (Stop2, Stop2));
        assert_eq!(peri("STM32WBA55CG", "LPUART1"), (Stop1, Stop1));
        assert_eq!(peri("STM32WL55JC", "IPCC"), (Stop2, Stop2));
    }
}
