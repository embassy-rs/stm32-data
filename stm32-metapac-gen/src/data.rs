use serde::Deserialize;
use stm32_data_macros::EnumDebug;

pub mod ir {
    use super::*;

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct IR {
        pub blocks: Vec<Block>,
        pub fieldsets: Vec<FieldSet>,
        pub enums: Vec<Enum>,
    }

    impl IR {
        pub fn from_chiptool(ir: chiptool::ir::IR) -> Self {
            let mut blocks: Vec<Block> = ir
                .blocks
                .iter()
                .map(|(name, block)| {
                    let items = block
                        .items
                        .iter()
                        .map(|item| BlockItem {
                            name: item.name.clone(),
                            description: item.description.clone(),
                            array: item.array.as_ref().map(|array| match &array {
                                chiptool::ir::Array::Regular(regular_array) => Array::Regular(RegularArray {
                                    len: regular_array.len,
                                    stride: regular_array.stride,
                                }),
                                chiptool::ir::Array::Cursed(cursed_array) => Array::Cursed(CursedArray {
                                    offsets: cursed_array.offsets.clone(),
                                }),
                            }),
                            byte_offset: item.byte_offset,
                            inner: match &item.inner {
                                chiptool::ir::BlockItemInner::Block(block) => BlockItemInner::Block(BlockItemBlock {
                                    block: block.block.clone(),
                                }),
                                chiptool::ir::BlockItemInner::Register(register) => {
                                    BlockItemInner::Register(Register {
                                        access: match register.access {
                                            chiptool::ir::Access::Read => Access::Read,
                                            chiptool::ir::Access::ReadWrite => Access::ReadWrite,
                                            chiptool::ir::Access::Write => Access::Write,
                                        },
                                        bit_size: register.bit_size,
                                        fieldset: register
                                            .fieldset
                                            .as_ref()
                                            .map(|fieldset| fieldset.strip_prefix("regs::").unwrap().to_string()),
                                    })
                                }
                            },
                        })
                        .collect();

                    #[allow(clippy::redundant_field_names)]
                    Block {
                        name: name.to_string(),
                        items: items,
                        extends: block.extends.clone(),
                        description: block.description.clone(),
                    }
                })
                .collect();

            blocks.sort_by_key(|b| b.name.clone());

            let mut fieldsets: Vec<FieldSet> = ir
                .fieldsets
                .iter()
                .map(|(name, fieldset)| {
                    let fields = fieldset
                        .fields
                        .iter()
                        .map(|field| Field {
                            name: field.name.clone(),
                            description: field.description.clone(),
                            bit_offset: match &field.bit_offset {
                                chiptool::ir::BitOffset::Regular(offset) => {
                                    BitOffset::Regular(RegularBitOffset { offset: *offset })
                                }
                                chiptool::ir::BitOffset::Cursed(ranges) => {
                                    BitOffset::Cursed(CursedBitOffset { ranges: ranges.clone() })
                                }
                            },
                            bit_size: field.bit_size,
                            array: field.array.as_ref().map(|array| match &array {
                                chiptool::ir::Array::Regular(regular_array) => Array::Regular(RegularArray {
                                    len: regular_array.len,
                                    stride: regular_array.stride,
                                }),
                                chiptool::ir::Array::Cursed(cursed_array) => Array::Cursed(CursedArray {
                                    offsets: cursed_array.offsets.clone(),
                                }),
                            }),
                            enumm: field
                                .enumm
                                .as_ref()
                                .map(|fieldset| fieldset.strip_prefix("vals::").unwrap().to_string()),
                        })
                        .collect();

                    #[allow(clippy::redundant_field_names)]
                    FieldSet {
                        name: name.strip_prefix("regs::").unwrap().to_owned(),
                        fields: fields,
                        extends: fieldset.extends.clone(),
                        description: fieldset.description.clone(),
                        bit_size: fieldset.bit_size,
                    }
                })
                .collect();

            fieldsets.sort_by_key(|f| f.name.clone());

            let mut enums: Vec<Enum> = ir
                .enums
                .iter()
                .map(|(name, enumm)| {
                    let variants = enumm
                        .variants
                        .iter()
                        .map(|variant| EnumVariant {
                            name: variant.name.clone(),
                            description: variant.description.clone(),
                            value: variant.value,
                        })
                        .collect();

                    #[allow(clippy::redundant_field_names)]
                    Enum {
                        name: name.strip_prefix("vals::").unwrap().to_owned(),
                        description: enumm.description.clone(),
                        bit_size: enumm.bit_size,
                        variants: variants,
                    }
                })
                .collect();

            enums.sort_by_key(|e| e.name.clone());

            Self {
                blocks,
                fieldsets,
                enums,
            }
        }
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct Block {
        pub name: String,
        pub extends: Option<String>,

        pub description: Option<String>,
        pub items: Vec<BlockItem>,
    }

    // Notice:
    // BlockItem has custom Debug implement,
    // when modify the struct, make sure Debug impl reflect the change.
    #[derive(Eq, PartialEq, Clone, Deserialize)]
    pub struct BlockItem {
        pub name: String,
        pub description: Option<String>,

        pub array: Option<Array>,
        pub byte_offset: u32,

        pub inner: BlockItemInner,
    }

    // Notice:
    // Debug implement AFFECT OUTPUT METAPAC, modify with caution
    impl std::fmt::Debug for BlockItem {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("BlockItem")
                .field("name", &self.name)
                .field("description", &self.description)
                .field("array", &self.array)
                .field("byte_offset", &format_args!("{:#x}", self.byte_offset))
                .field("inner", &self.inner)
                .finish()
        }
    }

    #[derive(EnumDebug, Eq, PartialEq, Clone, Deserialize)]
    pub enum BlockItemInner {
        Block(BlockItemBlock),
        Register(Register),
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct Register {
        pub access: Access,
        pub bit_size: u32,
        pub fieldset: Option<String>,
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct BlockItemBlock {
        pub block: String,
    }

    #[derive(EnumDebug, Eq, PartialEq, Clone, Deserialize)]
    pub enum Access {
        ReadWrite,
        Read,
        Write,
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct FieldSet {
        pub name: String,
        pub extends: Option<String>,

        pub description: Option<String>,
        pub bit_size: u32,
        pub fields: Vec<Field>,
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct Field {
        pub name: String,
        pub description: Option<String>,

        pub bit_offset: BitOffset,
        pub bit_size: u32,
        pub array: Option<Array>,
        pub enumm: Option<String>,
    }

    #[derive(EnumDebug, Eq, PartialEq, Clone, Deserialize)]
    pub enum Array {
        Regular(RegularArray),
        Cursed(CursedArray),
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct RegularArray {
        pub len: u32,
        pub stride: u32,
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct CursedArray {
        pub offsets: Vec<u32>,
    }

    #[derive(EnumDebug, Eq, PartialEq, Clone, Deserialize)]
    pub enum BitOffset {
        Regular(RegularBitOffset),
        Cursed(CursedBitOffset),
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct RegularBitOffset {
        pub offset: u32,
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct CursedBitOffset {
        pub ranges: Vec<core::ops::RangeInclusive<u32>>,
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct Enum {
        pub name: String,
        pub description: Option<String>,
        pub bit_size: u32,
        pub variants: Vec<EnumVariant>,
    }

    #[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
    pub struct EnumVariant {
        pub name: String,
        pub description: Option<String>,
        pub value: u64,
    }
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct Chip {
    pub name: String,
    pub family: String,
    pub line: String,
    pub cores: Vec<Core>,
    pub memory: Vec<Vec<MemoryRegion>>,
    pub packages: Vec<Package>,
    #[serde(default)]
    pub power: Option<Power>,
    #[serde(default)]
    pub adc_calibration: Option<AdcCalibration>,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct Power {
    #[serde(default)]
    pub stopwuck: bool,
    #[serde(default)]
    pub modes: Vec<PowerMode>,
}

#[derive(EnumDebug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub enum PowerModeKind {
    Stop0,
    Stop1,
    Stop2,
    Stop3,
    StopMr,
    StopLp,
    Stop,
    Deepstop,
    UltraDeepstop,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct PowerMode {
    pub kind: PowerModeKind,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub struct AdcCalibration {
    #[serde(default)]
    pub vrefint: Option<VrefCalibration>,
    #[serde(default)]
    pub temp: Option<TempCalibration>,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub struct VrefCalibration {
    pub vref_mv: u16,
    pub cal_bits: u8,
}

#[derive(EnumDebug, Eq, PartialEq, Clone, Copy, Deserialize)]
#[serde(tag = "equation", rename_all = "snake_case")]
pub enum TempCalibration {
    TwoPoint(TwoPointTempCal),
    OnePoint(OnePointTempCal),
    Nominal(NominalTempCal),
}

#[derive(Debug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub struct TwoPointTempCal {
    pub vref_mv: u16,
    pub cal_bits: u8,
    pub cal1_temp_c: i16,
    pub cal2_temp_c: i16,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub struct OnePointTempCal {
    pub vref_mv: u16,
    pub cal_bits: u8,
    pub cal1_temp_c: i16,
    pub avg_slope_uv_per_c: i32,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub struct NominalTempCal {
    pub ref_temp_c: i16,
    pub v_ref_mv: u16,
    pub avg_slope_uv_per_c: i32,
}

// Notice:
// MemoryRegion has custom Debug implement,
// when modify the struct, make sure Debug impl reflect the change.
#[derive(Eq, PartialEq, Clone, Deserialize)]
pub struct MemoryRegion {
    pub name: String,
    pub kind: MemoryRegionKind,
    pub address: u32,
    pub size: u32,
    pub settings: Option<FlashSettings>,
}

// Notice:
// Debug implement AFFECT OUTPUT METAPAC, modify with caution
impl std::fmt::Debug for MemoryRegion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryRegion")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("address", &format_args!("{:#x}", self.address))
            .field("size", &self.size)
            .field("settings", &self.settings)
            .finish()
    }
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct FlashSettings {
    pub erase_size: u32,
    pub write_size: u32,
    pub erase_value: u8,
}

#[derive(EnumDebug, Eq, PartialEq, Clone, Deserialize)]
pub enum MemoryRegionKind {
    #[serde(rename = "flash")]
    Flash,
    #[serde(rename = "ram")]
    Ram,
    #[serde(rename = "eeprom")]
    Eeprom,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct Core {
    pub name: String,
    pub peripherals: Vec<Peripheral>,
    #[serde(default)]
    pub nvic_priority_bits: Option<u8>,
    pub interrupts: Vec<Interrupt>,
    pub dma_channels: Vec<DmaChannel>,
    pub pins: Vec<Pin>,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct Interrupt {
    pub name: String,
    pub number: u32,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct Package {
    pub name: String,
    pub package: String,
}

// Notice:
// Peripheral has custom Debug implement,
// when modify struct, make sure Debug impl reflect the change.
#[derive(Eq, PartialEq, Clone, Deserialize)]
pub struct Peripheral {
    pub name: String,
    pub address: u64,
    #[serde(default)]
    pub registers: Option<PeripheralRegisters>,
    #[serde(default)]
    pub rcc: Option<PeripheralRcc>,
    #[serde(default)]
    pub usb: Option<PeripheralUsb>,
    #[serde(default)]
    pub pins: Vec<PeripheralPin>,
    #[serde(default)]
    pub dma_channels: Vec<PeripheralDmaChannel>,
    /// Memory regions this DMA controller is allowed to access, by name
    /// (matching the chip's `Memory` entries). `None` (the default) means
    /// every region.
    #[serde(default)]
    pub dma_memory_regions: Option<Vec<String>>,
    #[serde(default)]
    pub triggers: Vec<PeripheralTrigger>,
    #[serde(default)]
    pub interrupts: Vec<PeripheralInterrupt>,
    #[serde(default)]
    pub afio: Option<PeripheralAfio>,
}

// Notice:
// Debug implement AFFECT OUTPUT METAPAC, modify with caution
impl std::fmt::Debug for Peripheral {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Peripheral")
            .field("name", &self.name)
            .field("address", &format_args!("{:#x}", self.address))
            .field("registers", &self.registers)
            .field("rcc", &self.rcc)
            .field("usb", &self.usb)
            .field("pins", &self.pins)
            .field("dma_channels", &self.dma_channels)
            .field(
                "dma_memory_regions",
                &DmaMemoryRegions(self.dma_memory_regions.as_deref()),
            )
            .field("triggers", &self.triggers)
            .field("interrupts", &self.interrupts)
            .field("afio", &self.afio)
            .finish()
    }
}

/// Debug shim for [`Peripheral::dma_memory_regions`]: renders the regions as
/// the metadata literal `None` or `Some(&["A", "B"])`.
///
/// The generated metadata stores them as `Option<&'static [&'static str]>`.
/// Plain `{:#?}` output would be `Some(` / `[` / `...` across lines, which is
/// neither a slice reference nor something `stringify`'s `: [` -> `: &[`
/// rewrite can repair.
struct DmaMemoryRegions<'a>(Option<&'a [String]>);

impl std::fmt::Debug for DmaMemoryRegions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Some(regions) = self.0 else {
            return f.write_str("None");
        };
        f.write_str("Some(&[")?;
        for (i, region) in regions.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            std::fmt::Debug::fmt(region, f)?;
        }
        f.write_str("])")
    }
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct PeripheralInterrupt {
    pub signal: String,
    pub interrupt: String,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct PeripheralAfio {
    pub register: String,
    pub field: String,
    #[serde(default)]
    pub values: Vec<PeripheralAfioValue>,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct PeripheralAfioValue {
    pub value: u8,
    #[serde(default)]
    pub pins: Vec<String>,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct PeripheralRcc {
    pub bus_clock: String,
    pub kernel_clock: PeripheralRccKernelClock,
    #[serde(default)]
    pub enable: Option<PeripheralRccRegister>,
    #[serde(default)]
    pub reset: Option<PeripheralRccRegister>,
    #[serde(default)]
    pub stop_enable: Option<PeripheralRccRegister>,
    #[serde(default)]
    pub autonomous_enable: Option<PeripheralRccRegister>,
    #[serde(default)]
    pub low_power: PeripheralLowPower,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
#[serde(untagged)]
pub enum PeripheralRccKernelClock {
    Clock(String),
    Mux(PeripheralRccMux),
}

/// Mirrors `stm32_data_serde::chip::core::peripheral::rcc::Mux`: one all-optional
/// struct covers a plain mux, a mux + prescaler, and a prescaler over a parent clock.
/// All fields optional so untagged deserialization reads every historical shape;
/// `validate` rejects what serde cannot (an all-`None` mux from a typo'd key).
#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct PeripheralRccMux {
    #[serde(default)]
    pub clock: Option<String>,
    #[serde(default)]
    pub register: Option<String>,
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub prescaler: Option<PeripheralRccRegister>,
}

impl PeripheralRccKernelClock {
    /// Reject combinations serde's untagged, all-optional `Mux` shape cannot: a
    /// typo'd key deserializes to an all-`None` mux, and a half-set
    /// `register`/`field` pair is meaningless.
    pub fn validate(&self) -> Result<(), String> {
        let Self::Mux(mux) = self else {
            return Ok(());
        };
        let has_parent = mux.clock.is_some();
        let has_mux = mux.register.is_some() || mux.field.is_some();
        if mux.register.is_some() != mux.field.is_some() {
            return Err("mux register and field must be set together".into());
        }
        if has_parent == has_mux {
            return Err(if has_parent {
                "clock and mux are mutually exclusive".into()
            } else {
                "neither clock nor mux set".into()
            });
        }
        Ok(())
    }
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct PeripheralRccRegister {
    pub register: String,
    pub field: String,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Default)]
pub struct PeripheralLowPower {
    #[serde(default)]
    pub modes: StopModes,
    #[serde(default)]
    pub autonomous: bool,
    #[serde(default)]
    pub wake_capable: bool,
    #[serde(default)]
    pub wake_exti: Option<u8>,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy, Deserialize, Default)]
pub struct StopModes {
    #[serde(default)]
    pub stop0: bool,
    #[serde(default)]
    pub stop1: bool,
    #[serde(default)]
    pub stop2: bool,
    #[serde(default)]
    pub stop3: bool,
}

/// USB controller capabilities, mirrored from `stm32_data_serde::chip::core::peripheral::Usb`.
#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct PeripheralUsb {
    pub kind: UsbKind,
    pub speed: UsbSpeed,
    /// Number of device endpoints, including EP0.
    pub device_endpoints: u8,
    /// Number of host channels (pipes).
    pub host_channels: u8,
    /// OTG DFIFO size in 32-bit words.
    #[serde(default)]
    pub ram_words: Option<u16>,
    /// PMA size in bytes.
    #[serde(default)]
    pub ram_bytes: Option<u16>,
    /// Number of dedicated TX FIFOs (OTG only).
    #[serde(default)]
    pub tx_fifo_count: Option<u8>,
    /// Minimum TX FIFO size, in words (OTG only).
    #[serde(default)]
    pub tx_fifo_min_words: Option<u16>,
    /// Fixed RX FIFO safety margin, in words (OTG only).
    #[serde(default)]
    pub rx_fifo_margin_words: Option<u16>,
    /// True if each IN endpoint has its own TX FIFO (OTG device mode).
    #[serde(default)]
    pub dedicated_tx_fifo: bool,
    /// PMA allocation granularity, in bytes (PMA only).
    #[serde(default)]
    pub pma_granularity: Option<u8>,
    /// Control endpoint (EP0) maximum packet size.
    pub ep0_max_packet_size: u16,
    /// Maximum control transfer packet size.
    pub max_packet_size_control: u16,
    /// Maximum bulk transfer packet size.
    pub max_packet_size_bulk: u16,
    /// Maximum interrupt transfer packet size.
    pub max_packet_size_interrupt: u16,
    /// Maximum isochronous transfer packet size.
    pub max_packet_size_iso: u16,
    /// Number of IN endpoints, including EP0.
    pub in_endpoints: u8,
    /// Number of OUT endpoints, including EP0.
    pub out_endpoints: u8,
    /// Transfer types that can use hardware double buffering.
    #[serde(default)]
    pub double_buffer_types: Vec<UsbEndpointType>,
    /// Largest packet size that can be double-buffered (0 if unsupported).
    pub double_buffer_max_packet_size: u16,
    /// Host RX FIFO safety margin, in words (OTG only).
    pub host_rx_fifo_margin_words: u16,
    /// Host non-periodic TX FIFO safety margin, in words (OTG only).
    pub host_nptx_fifo_margin_words: u16,
    /// Host periodic TX FIFO safety margin, in words (OTG only).
    pub host_ptx_fifo_margin_words: u16,
    /// True if host mode has a separate periodic TX FIFO (OTG only).
    #[serde(default)]
    pub host_ptx_fifo: bool,
    /// PHYs available to this instance.
    #[serde(default)]
    pub phys: Vec<UsbPhy>,
    /// True if VBUS sensing is available.
    #[serde(default)]
    pub vbus_sensing: bool,
    /// True if the OTG ID pin is available.
    #[serde(default)]
    pub id_pin: bool,
    /// True if a SOF output pin is available.
    #[serde(default)]
    pub sof_output: bool,
}

#[derive(EnumDebug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub enum UsbEndpointType {
    Control,
    Bulk,
    Interrupt,
    Isochronous,
}

#[derive(EnumDebug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub enum UsbPhy {
    /// PHY integrated in the STM32.
    Internal,
    /// External high-speed PHY behind the ULPI interface.
    Ulpi,
}

#[derive(EnumDebug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub enum UsbKind {
    /// Synopsys OTG core with a DFIFO.
    Otg,
    /// Full-speed core with a packet memory area and BTABLE.
    Pma,
}

#[derive(EnumDebug, Eq, PartialEq, Clone, Copy, Deserialize)]
pub enum UsbSpeed {
    Full,
    High,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct PeripheralPin {
    pub pin: String,
    pub signal: String,
    pub af: Option<u8>,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct Pin {
    pub name: String,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize)]
pub struct DmaChannel {
    pub name: String,
    pub dma: String,
    pub channel: u32,
    pub dmamux: Option<String>,
    pub dmamux_channel: Option<u32>,
    #[serde(default)]
    pub supports_2d: Option<bool>,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Hash)]
pub struct PeripheralDmaChannel {
    pub signal: String,
    pub channel: Option<String>,
    pub dmamux: Option<String>,
    #[serde(default)]
    pub remap: Vec<RemapInfo>,
    pub dma: Option<String>,
    pub request: Option<u32>,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Hash)]
pub struct PeripheralTrigger {
    pub signal: String,
    pub source: String,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Hash)]
pub struct RemapInfo {
    pub register: String,
    pub field: String,
    pub value: u8,
}

#[derive(Debug, Eq, PartialEq, Clone, Deserialize, Hash)]
pub struct PeripheralRegisters {
    pub kind: String,
    pub version: String,
    pub block: String,
    #[serde(default)]
    pub ir: String,
}
