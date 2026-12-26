pub mod ir {
    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct IR {
        pub blocks: &'static [Block],
        pub fieldsets: &'static [FieldSet],
        pub enums: &'static [Enum],
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct Block {
        pub name: &'static str,
        pub extends: Option<&'static str>,

        pub description: Option<&'static str>,
        pub items: &'static [BlockItem],
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct BlockItem {
        pub name: &'static str,
        pub description: Option<&'static str>,

        pub array: Option<Array>,
        pub byte_offset: u32,

        pub inner: BlockItemInner,
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub enum BlockItemInner {
        Block(BlockItemBlock),
        Register(Register),
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct Register {
        pub access: Access,
        pub bit_size: u32,
        pub fieldset: Option<&'static str>,
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct BlockItemBlock {
        pub block: &'static str,
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub enum Access {
        ReadWrite,
        Read,
        Write,
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct FieldSet {
        pub name: &'static str,
        pub extends: Option<&'static str>,

        pub description: Option<&'static str>,
        pub bit_size: u32,
        pub fields: &'static [Field],
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct Field {
        pub name: &'static str,
        pub description: Option<&'static str>,

        pub bit_offset: BitOffset,
        pub bit_size: u32,
        pub array: Option<Array>,
        pub enumm: Option<&'static str>,
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub enum Array {
        Regular(RegularArray),
        Cursed(CursedArray),
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct RegularArray {
        pub len: u32,
        pub stride: u32,
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct CursedArray {
        pub offsets: &'static [u32],
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub enum BitOffset {
        Regular(RegularBitOffset),
        Cursed(CursedBitOffset),
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct RegularBitOffset {
        pub offset: u32,
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct CursedBitOffset {
        pub ranges: &'static [core::ops::RangeInclusive<u32>],
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct Enum {
        pub name: &'static str,
        pub description: Option<&'static str>,
        pub bit_size: u32,
        pub variants: &'static [EnumVariant],
    }

    #[derive(Debug, Eq, PartialEq, Clone)]
    pub struct EnumVariant {
        pub name: &'static str,
        pub description: Option<&'static str>,
        pub value: u64,
    }
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct Metadata {
    pub name: &'static str,
    pub family: &'static str,
    pub line: &'static str,
    pub memory: &'static [&'static [MemoryRegion]],
    pub peripherals: &'static [Peripheral],
    pub nvic_priority_bits: Option<u8>,
    pub interrupts: &'static [Interrupt],
    pub dma_channels: &'static [DmaChannel],
    pub pins: &'static [Pin],
    pub power: Option<Power>,
    pub adc_calibration: Option<AdcCalibration>,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct Power {
    /// The modes the CPU can sleep in and resume from with program, peripheral-register and I/O
    /// state kept, ordered from shallowest (always `Sleep`) to deepest.
    pub modes: &'static [PowerMode],
}

/// A power mode, named as in the reference manual.
#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub enum PowerMode {
    Sleep,
    Stop0,
    Stop1,
    Stop2,
    StopMr,
    StopLp,
    Stop,
    Deepstop,
    UltraDeepstop,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub struct AdcCalibration {
    pub vrefint: Option<VrefCalibration>,
    pub temp: Option<TempCalibration>,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub struct VrefCalibration {
    pub vref_mv: u16,
    pub cal_bits: u8,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub enum TempCalibration {
    TwoPoint(TwoPointTempCal),
    OnePoint(OnePointTempCal),
    Nominal(NominalTempCal),
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub struct TwoPointTempCal {
    pub vref_mv: u16,
    pub cal_bits: u8,
    pub cal1_temp_c: i16,
    pub cal2_temp_c: i16,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub struct OnePointTempCal {
    pub vref_mv: u16,
    pub cal_bits: u8,
    pub cal1_temp_c: i16,
    pub avg_slope_uv_per_c: i32,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub struct NominalTempCal {
    pub ref_temp_c: i16,
    pub v_ref_mv: u16,
    pub avg_slope_uv_per_c: i32,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct MemoryRegion {
    pub name: &'static str,
    pub kind: MemoryRegionKind,
    pub address: u32,
    pub size: u32,
    pub settings: Option<FlashSettings>,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct FlashSettings {
    pub erase_size: u32,
    pub write_size: u32,
    pub erase_value: u8,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub enum MemoryRegionKind {
    Flash,
    Ram,
    Eeprom,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct Interrupt {
    pub name: &'static str,
    pub number: u32,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct Package {
    pub name: &'static str,
    pub package: &'static str,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct Peripheral {
    pub name: &'static str,
    pub address: u64,
    pub registers: Option<PeripheralRegisters>,
    pub rcc: Option<PeripheralRcc>,
    /// Set on every peripheral with `rcc` when the chip has `power`.
    pub power: Option<PeripheralPower>,
    pub pins: &'static [PeripheralPin],
    pub dma_channels: &'static [PeripheralDmaChannel],
    /// Memory regions this DMA controller is allowed to access, by name
    /// (matching the chip's `Memory` entries). `None` means every region.
    pub dma_memory_regions: Option<&'static [&'static str]>,
    pub triggers: &'static [PeripheralTrigger],
    pub interrupts: &'static [PeripheralInterrupt],
    pub afio: Option<PeripheralAfio>,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralRegisters {
    pub kind: &'static str,
    pub version: &'static str,
    pub block: &'static str,
    pub ir: &'static ir::IR,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralInterrupt {
    pub signal: &'static str,
    pub interrupt: &'static str,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralAfio {
    pub register: &'static str,
    pub field: &'static str,
    pub values: &'static [PeripheralAfioValue],
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralAfioValue {
    pub value: u8,
    pub pins: &'static [&'static str],
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralRcc {
    pub bus_clock: &'static str,
    pub kernel_clock: PeripheralRccKernelClock,
    pub enable: Option<PeripheralRccRegister>,
    pub reset: Option<PeripheralRccRegister>,
    /// Keeps the clock on while the CPU sleeps: `xxSMEN`, `xxLPEN` or `xxSLPEN`,
    /// depending on the family. On some families it also gates the clock in Stop.
    pub sleep_enable: Option<PeripheralRccRegister>,
    /// Keeps the clock on in Stop, separate from `sleep_enable`: `xxSTPEN` (U3).
    pub stop_enable: Option<PeripheralRccRegister>,
    /// Autonomous mode enable: `xxAMEN` in `SRDAMR` (U5, H7A3/B3) or `D3AMR` (H7).
    pub autonomous_enable: Option<PeripheralRccRegister>,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralRccRegister {
    pub register: &'static str,
    pub field: &'static str,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub enum PeripheralRccKernelClock {
    Clock(&'static str),
    Mux(PeripheralRccMux),
}

/// One struct covers a plain mux, a mux with a prescaler, and a prescaler over a
/// parent clock (no mux). Invariant: exactly one of `clock` / (`register` + `field`)
/// is set; `prescaler` is optional on top.
#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralRccMux {
    pub clock: Option<&'static str>,
    pub register: Option<&'static str>,
    pub field: Option<&'static str>,
    pub prescaler: Option<PeripheralRccRegister>,
}

/// The deepest power modes a peripheral tolerates. Both are one of the chip's `Power::modes`.
#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub struct PeripheralPower {
    /// While operating: it keeps working, provided its kernel clock is one that runs (or is
    /// started on demand) in that mode.
    pub active_deepest_mode: PowerMode,
    /// While enabled and idle: its registers are kept, and it may stay enabled.
    pub idle_deepest_mode: PowerMode,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralPin {
    pub pin: &'static str,
    pub signal: &'static str,
    pub af: Option<u8>,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct Pin {
    pub name: &'static str,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct DmaChannel {
    pub name: &'static str,
    pub dma: &'static str,
    pub channel: u32,
    pub dmamux: Option<&'static str>,
    pub dmamux_channel: Option<u32>,
    pub supports_2d: Option<bool>,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralDmaChannel {
    pub signal: &'static str,
    pub channel: Option<&'static str>,
    pub dmamux: Option<&'static str>,
    pub dma: Option<&'static str>,
    pub remap: &'static [RemapInfo],
    pub request: Option<u32>,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralTrigger {
    /// Name of the trigger input, for example `EXT_TRG`.
    pub input: &'static str,
    /// Sources that the input can select.
    pub sources: &'static [PeripheralTriggerSource],
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralTriggerSource {
    /// Value of the register field that selects this source.
    pub value: u8,
    pub source: &'static str,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct RemapInfo {
    pub register: &'static str,
    pub field: &'static str,
    pub value: u8,
}
