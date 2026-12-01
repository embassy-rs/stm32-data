use std::collections::HashMap;

use stm32_data_serde::chip::Memory;
use stm32_data_serde::chip::memory::{self, Access, Settings};

use crate::util::new_regex_map;

struct Mem {
    name: String,
    address: u32,
    size: u32,
    access: Option<Access>,
}

fn access(access: &str) -> Access {
    Access {
        read: access.contains('r'),
        write: access.contains('w'),
        execute: access.contains('x'),
    }
}

/// One entry of `data/memory.yaml`: a chip pattern plus the data matched for
/// it. Entries are matched in order and the first match wins, which is why the
/// file is a list rather than a map.
#[derive(serde::Deserialize)]
struct Entry<T> {
    pattern: String,
    variants: Vec<T>,
}

/// A single memory region of a `mems` entry.
#[derive(serde::Deserialize)]
struct MemSpec {
    name: String,
    address: u32,
    #[serde(flatten)]
    size: Size,
    #[serde(default)]
    access: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Size {
    SizeKb(u32),
    SizeBytes(u32),
}

#[derive(serde::Deserialize)]
struct FlashInfo {
    write_size: u32,
    /// Erase region sizes as `(sector size, sector count)` pairs.
    erase_size: Vec<(u32, u32)>,
    /// If erasing flash memory leaves behind 1's: 0xFF; If 0's: 0x00
    erase_value: u8,
}

/// One `dma_access` entry: the regions the listed DMA controllers of a chip
/// pattern may access. A DMA controller that is absent from the map can
/// access every region of the chip and gets no field in the generated JSON.
#[derive(serde::Deserialize)]
struct DmaAccessEntry {
    pattern: String,
    /// DMA controller instance name -> memory region names.
    dma: HashMap<String, Vec<String>>,
}

#[derive(serde::Deserialize)]
struct MemoryYaml {
    mems: Vec<Entry<Vec<MemSpec>>>,
    flash_info: Vec<Entry<FlashInfo>>,
    #[serde(default)]
    dma_access: Vec<DmaAccessEntry>,
}

pub struct ChipMemories {
    mems: regex_map::RegexMap<Vec<Vec<Mem>>>,
    flash_info: regex_map::RegexMap<Vec<FlashInfo>>,
    dma_access: regex_map::RegexMap<HashMap<String, Vec<String>>>,
}

impl ChipMemories {
    pub fn new() -> Self {
        let yaml: MemoryYaml = serde_yaml::from_str(
            &std::fs::read_to_string("data/memory.yaml").expect("failed to read data/memory.yaml"),
        )
        .expect("invalid data/memory.yaml");
        Self {
            mems: new_regex_map(yaml.mems.into_iter().map(|entry| {
                let variants = entry
                    .variants
                    .into_iter()
                    .map(|variant| {
                        variant
                            .into_iter()
                            .map(|spec| Mem {
                                name: spec.name,
                                address: spec.address,
                                size: match spec.size {
                                    Size::SizeKb(kib) => kib * 1024,
                                    Size::SizeBytes(bytes) => bytes,
                                },
                                access: spec.access.as_deref().map(access),
                            })
                            .collect()
                    })
                    .collect();
                (entry.pattern, variants)
            })),
            flash_info: new_regex_map(yaml.flash_info.into_iter().map(|entry| (entry.pattern, entry.variants))),
            dma_access: new_regex_map(yaml.dma_access.into_iter().map(|entry| (entry.pattern, entry.dma))),
        }
    }

    /// The `dma_access` entry of `data/memory.yaml` matching `chip`, if any.
    ///
    /// Maps a DMA controller instance to the memory regions it is allowed to
    /// access. A controller missing from that map - or a chip with no
    /// matching entry at all - can access every region of the chip and
    /// carries no `dma_memory_regions` field in the generated JSON.
    pub fn dma_access(&self, chip: &str) -> Option<&HashMap<String, Vec<String>>> {
        self.dma_access.get(chip).next()
    }

    pub fn get(&self, chip: &str) -> Vec<Vec<Memory>> {
        let mems_variations = self.mems.get(chip).next().unwrap_or_else(|| {
            panic!("no mems entry matched chip {chip}; add a pattern to `mems` in data/memory.yaml")
        });
        let flash_variations = self.flash_info.get(chip).next().unwrap_or_else(|| {
            panic!("no flash_info entry matched chip {chip}; add a pattern to `flash_info` in data/memory.yaml")
        });

        assert_eq!(
            mems_variations.len(),
            flash_variations.len(),
            "All memory variants must be present in both the mems and the flash info: {chip}"
        );

        mems_variations
            .iter()
            .zip(flash_variations)
            .map(|(mems, flash)| {
                let mut res = Vec::new();

                for mem in mems {
                    if mem.name.starts_with("BANK") {
                        if flash.erase_size.len() == 1 || mem.size <= flash.erase_size[0].0 * flash.erase_size[0].1 {
                            res.push(Memory {
                                name: mem.name.to_string(),
                                address: mem.address,
                                size: mem.size,
                                kind: memory::Kind::Flash,
                                settings: Some(Settings {
                                    write_size: flash.write_size,
                                    erase_size: flash.erase_size[0].0,
                                    erase_value: flash.erase_value,
                                }),
                                access: mem.access,
                            });
                        } else {
                            let mut offs = 0;
                            for (i, &(erase_size, count)) in flash.erase_size.iter().enumerate() {
                                if offs >= mem.size {
                                    break;
                                }
                                let left = mem.size - offs;
                                let mut size = left;
                                if i != flash.erase_size.len() - 1 {
                                    size = size.min(erase_size * count);
                                }
                                #[allow(clippy::redundant_field_names)]
                                res.push(Memory {
                                    name: format!("{}_REGION_{}", mem.name, i + 1),
                                    address: mem.address + offs,
                                    size: size,
                                    kind: memory::Kind::Flash,
                                    settings: Some(Settings {
                                        write_size: flash.write_size,
                                        erase_size: erase_size,
                                        erase_value: flash.erase_value,
                                    }),
                                    access: mem.access,
                                });
                                offs += size;
                            }
                        }
                    } else if mem.name == "OTP" {
                        res.push(Memory {
                            name: mem.name.to_string(),
                            address: mem.address,
                            size: mem.size,
                            kind: memory::Kind::Flash,
                            settings: Some(Settings {
                                write_size: flash.write_size,
                                erase_size: 0,
                                erase_value: flash.erase_value,
                            }),
                            access: mem.access,
                        });
                    } else if mem.name.starts_with("EEPROM") {
                        res.push(Memory {
                            name: mem.name.to_string(),
                            address: mem.address,
                            size: mem.size,
                            kind: memory::Kind::Eeprom,
                            settings: None,
                            access: mem.access,
                        });
                    } else {
                        let mut kind = memory::Kind::Ram;
                        if mem.name.contains("FLASH") || mem.name.contains("AXIICP") {
                            kind = memory::Kind::Flash;
                        }
                        res.push(Memory {
                            name: mem.name.to_string(),
                            address: mem.address,
                            size: mem.size,
                            kind,
                            settings: None,
                            access: mem.access,
                        });
                    }
                }

                res.sort_by_key(|m| (m.address, m.name.clone()));

                res
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::chdir_repo_root;

    /// Pin down the `dma_access` showcase entries: restricted controllers
    /// resolve to their allowed region lists, and everything else falls back
    /// to the default (all regions, no JSON field).
    #[test]
    fn dma_access_entries() {
        chdir_repo_root();
        let memories = ChipMemories::new();

        // RM0090: the F4 CCM RAM is not part of the bus matrix, so neither
        // DMA controller can reach it.
        let f407 = memories.dma_access("STM32F407VG").unwrap();
        assert!(f407["DMA1"].contains(&"SRAM".to_string()));
        assert!(!f407["DMA1"].contains(&"CCMRAM".to_string()));

        // RM0433: DMA1/DMA2 cannot reach the TCMs, BDMA only reaches D3.
        let h743 = memories.dma_access("STM32H743ZIT6").unwrap();
        assert!(!h743["DMA1"].contains(&"DTCM".to_string()));
        assert_eq!(h743["BDMA"], ["SRAM4", "BKPSRAM"]);

        // RM0456: SRAM4 is the only SRAM the LPDMA1 can access.
        let u535 = memories.dma_access("STM32U535RE").unwrap();
        assert_eq!(u535["LPDMA1"], ["SRAM4"]);

        // Controllers that can reach every region have no entry at all.
        assert!(memories.dma_access("STM32F103C8").is_none());
        assert!(memories.dma_access("STM32G474RE").is_none());
        assert!(memories.dma_access("STM32H745IG").is_none());
    }
}
