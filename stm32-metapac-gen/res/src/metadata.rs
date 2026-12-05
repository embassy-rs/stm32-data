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
    pub stopwuck: bool,
    pub modes: &'static [PowerMode],
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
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

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PowerMode {
    pub kind: PowerModeKind,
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
    pub usb: Option<PeripheralUsb>,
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
    pub stop_enable: Option<PeripheralRccRegister>,
    pub autonomous_enable: Option<PeripheralRccRegister>,
    pub low_power: PeripheralLowPower,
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

#[derive(Debug, Eq, PartialEq, Clone, Default)]
pub struct PeripheralLowPower {
    pub modes: StopModes,
    pub autonomous: bool,
    pub wake_capable: bool,
    pub wake_exti: Option<u8>,
}

/// USB controller capabilities, mirrored from `data/usb.yaml`.
#[derive(Debug, Eq, PartialEq, Clone)]
pub struct PeripheralUsb {
    pub kind: UsbKind,
    pub speed: UsbSpeed,
    /// Number of device endpoints, including EP0.
    pub device_endpoints: u8,
    /// Number of host channels (pipes).
    pub host_channels: u8,
    /// OTG DFIFO size in 32-bit words.
    pub ram_words: Option<u16>,
    /// PMA size in bytes.
    pub ram_bytes: Option<u16>,
    /// Number of dedicated TX FIFOs (OTG only).
    pub tx_fifo_count: Option<u8>,
    /// Minimum TX FIFO size, in words (OTG only).
    pub tx_fifo_min_words: Option<u16>,
    /// Fixed RX FIFO safety margin, in words (OTG only).
    pub rx_fifo_margin_words: Option<u16>,
    /// True if each IN endpoint has its own TX FIFO (OTG device mode).
    pub dedicated_tx_fifo: bool,
    /// PMA allocation granularity, in bytes (PMA only).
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
    pub double_buffer_types: &'static [UsbEndpointType],
    /// Largest packet size that can be double-buffered (0 if unsupported).
    pub double_buffer_max_packet_size: u16,
    /// Host RX FIFO safety margin, in words (OTG only).
    pub host_rx_fifo_margin_words: u16,
    /// Host non-periodic TX FIFO safety margin, in words (OTG only).
    pub host_nptx_fifo_margin_words: u16,
    /// Host periodic TX FIFO safety margin, in words (OTG only).
    pub host_ptx_fifo_margin_words: u16,
    /// True if host mode has a separate periodic TX FIFO (OTG only).
    pub host_ptx_fifo: bool,
    /// PHYs available to this instance.
    pub phys: &'static [UsbPhy],
    /// True if VBUS sensing is available.
    pub vbus_sensing: bool,
    /// True if the OTG ID pin is available.
    pub id_pin: bool,
    /// True if a SOF output pin is available.
    pub sof_output: bool,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub enum UsbEndpointType {
    Control,
    Bulk,
    Interrupt,
    Isochronous,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub enum UsbPhy {
    /// PHY integrated in the STM32.
    Internal,
    /// External high-speed PHY behind the ULPI interface.
    Ulpi,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub enum UsbKind {
    /// Synopsys OTG core with a DFIFO.
    Otg,
    /// Full-speed core with a packet memory area and BTABLE.
    Pma,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub enum UsbSpeed {
    Full,
    High,
}

#[derive(Debug, Eq, PartialEq, Clone, Copy, Default)]
pub struct StopModes {
    pub stop0: bool,
    pub stop1: bool,
    pub stop2: bool,
    pub stop3: bool,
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
    pub signal: &'static str,
    pub source: &'static str,
}

#[derive(Debug, Eq, PartialEq, Clone)]
pub struct RemapInfo {
    pub register: &'static str,
    pub field: &'static str,
    pub value: u8,
}
