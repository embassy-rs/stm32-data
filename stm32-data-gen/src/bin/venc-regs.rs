//! Generates `data/registers/venc_v1.yaml` (STM32N6 VENC) with register fields.
//!
//! The SVD describes every VENC register as one 32-bit `SWREG_FIELD`, and
//! RM0486 refers to the VeriSilicon documentation for the fields. The field
//! layout comes from the `H1REG(...)` tables of the VeriSilicon encoder in
//! STM32CubeN6 (`Middlewares/Third_Party/VideoEncoder/inc`, BSD-3-Clause),
//! which `./d download-all` puts in `sources/venc`.
//!
//! - The register list, register descriptions and access come from
//!   `sources/svd/stm32n657.svd`. Registers that the SVD doesn't have
//!   (reserved in RM0486) are dropped.
//! - Field names, positions and descriptions come from the CubeN6 tables.
//!   `HEnc` is stripped and the names are converted to upper snake case.
//! - The tables are shared with VP8 encoders. The N6 encoder only does H.264
//!   and JPEG, so fields the driver only writes for VP8 are dropped (see
//!   `DROP`), as are the checkpoint rate control fields that the H.264
//!   multi-reference fields replaced (the driver only writes `CPDist` = 0).
//! - H.264 and JPEG use some registers differently, so fields may overlap.
//!
//! Usage: `cargo run --release --bin venc-regs`

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use chiptool::ir::{Access, BitOffset, Block, BlockItem, BlockItemInner, Field, FieldSet, IR, Register};
use lazy_regex::regex;
use regex::RegexSet;
use serde::Deserialize;

const SVD: &str = "sources/svd/stm32n657.svd";
const OUTPUT: &str = "data/registers/venc_v1.yaml";
const TABLES: &[&str] = &["sources/venc/encswhwregisters.h", "sources/venc/reg_table_v7.h"];

/// Table fields that don't apply to the N6 encoder.
const DROP: &[&str] = &[
    // VP8 only.
    r"Vp8",
    r"^HEncBaseRef(Lum|Chr)2(_MSB)?$",
    r"^HEncBasePartition\d(_MSB)?$",
    // Checkpoint rate control, overlaps the H.264 multi-reference fields.
    r"^HEncCP(\d+WordTarget|WordError\d+|DeltaQp\d+)$",
];

// The parts of the SVD that are needed here.

#[derive(Deserialize)]
struct Device {
    peripherals: Peripherals,
}

#[derive(Deserialize)]
struct Peripherals {
    peripheral: Vec<Peripheral>,
}

#[derive(Deserialize)]
struct Peripheral {
    name: String,
    registers: Option<Registers>,
}

#[derive(Deserialize)]
struct Registers {
    #[serde(default)]
    register: Vec<SvdRegister>,
}

#[derive(Deserialize)]
struct SvdRegister {
    name: String,
    description: Option<String>,
    #[serde(rename = "addressOffset")]
    address_offset: String,
    access: Option<String>,
    fields: Option<SvdFields>,
}

#[derive(Deserialize)]
struct SvdFields {
    #[serde(default)]
    field: Vec<SvdField>,
}

#[derive(Deserialize)]
struct SvdField {
    access: Option<String>,
}

/// A VENC register in the SVD.
struct Reg {
    name: String,
    description: Option<String>,
    access: Access,
}

/// One `H1REG(name, base, mask, lsb, trace, rw, desc)` entry.
struct TableField {
    name: String,
    offset: u32,
    mask: u32,
    lsb: u32,
    description: String,
}

impl TableField {
    fn into_field(self) -> Result<Field> {
        let bit_size = self.mask.count_ones();
        // The mask must be one run of `bit_size` ones that starts at `lsb`.
        ensure!(
            self.mask.trailing_zeros() == self.lsb && self.mask.leading_zeros() + bit_size + self.lsb == 32,
            "{}: mask {:#010x} doesn't match lsb {}",
            self.name,
            self.mask,
            self.lsb
        );
        Ok(Field {
            name: field_name(&self.name),
            description: (!self.description.is_empty()).then_some(self.description),
            bit_offset: BitOffset::Regular(self.lsb),
            bit_size,
            array: None,
            enumm: None,
        })
    }
}

/// `HEncIRQRfcBufOverflow` -> `IRQ_RFC_BUF_OVERFLOW`
fn field_name(name: &str) -> String {
    let name = name.strip_prefix("HEnc").unwrap_or(name);
    // `IRQRfcBufOverflow` -> `IRQ_RfcBufOverflow`
    let name = regex!("([A-Z])([A-Z][a-z])").replace_all(name, "${1}_${2}");
    // `IRQ_RfcBufOverflow` -> `IRQ_Rfc_Buf_Overflow`
    let name = regex!("([a-z0-9])([A-Z])").replace_all(&name, "${1}_${2}");
    name.to_ascii_uppercase()
}

fn parse_int(s: &str) -> Result<u32> {
    let s = s.trim();
    Ok(match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16)?,
        None => s.parse()?,
    })
}

/// The VENC registers in the SVD, by offset.
fn read_svd() -> Result<BTreeMap<u32, Reg>> {
    let xml = std::fs::read_to_string(SVD).with_context(|| format!("reading {SVD}, run `./d download-all`"))?;
    let device: Device = quick_xml::de::from_str(&xml)?;
    let venc = device
        .peripherals
        .peripheral
        .into_iter()
        .find(|p| p.name == "VENC")
        .context("no VENC peripheral in the SVD")?;

    let mut regs = BTreeMap::new();
    for reg in venc.registers.context("VENC has no registers")?.register {
        // The register access is usually only given on its single field.
        let access = reg
            .access
            .or_else(|| reg.fields.and_then(|f| f.field.into_iter().find_map(|f| f.access)));
        let access = match access.as_deref() {
            Some("read-only") => Access::Read,
            Some("write-only") => Access::Write,
            _ => Access::ReadWrite,
        };
        let name = reg.name.strip_prefix("VENC_").unwrap_or(&reg.name).to_string();
        let description = reg
            .description
            .map(|d| d.split_whitespace().collect::<Vec<_>>().join(" "));
        regs.insert(
            parse_int(&reg.address_offset)?,
            Reg {
                name,
                description,
                access,
            },
        );
    }
    Ok(regs)
}

/// The fields in the CubeN6 tables.
fn read_tables() -> Result<Vec<TableField>> {
    let comment = regex!(r"(?s)/\*.*?\*/");
    let entry = regex!(
        r#"(?x)
        H1REG\(
            \s* (\w+) \s*,             # name
            \s* (\w+) \s*,             # base
            \s* (\w+) \s*,             # mask
            \s* (\d+) \s*,             # lsb
            \s* \d+ \s*,               # trace
            \s* (?:RO|WO|RW) \s*,      # rw
            \s* "([^"]*)" \s*          # desc
        \)"#
    );

    let mut fields = Vec::new();
    for table in TABLES {
        let text =
            std::fs::read_to_string(table).with_context(|| format!("reading {table}, run `./d download-all`"))?;
        let text = comment.replace_all(&text, "");

        let fields_before = fields.len();
        for c in entry.captures_iter(&text) {
            fields.push(TableField {
                name: c[1].to_string(),
                offset: parse_int(&c[2])?,
                mask: parse_int(&c[3])?,
                lsb: c[4].parse()?,
                description: c[5].trim().to_string(),
            });
        }

        // Every `H1REG(` except the macro definition must have been parsed.
        let found = fields.len() - fields_before;
        let total = text.matches("H1REG(").count() - text.matches("define H1REG(").count();
        ensure!(found == total, "{table}: parsed {found} of {total} H1REG entries");
    }
    Ok(fields)
}

/// Builds the VENC block, with a fieldset for every register that has fields.
fn build_ir(regs: BTreeMap<u32, Reg>, mut fields_by_offset: BTreeMap<u32, Vec<Field>>) -> Result<IR> {
    let mut ir = IR::new();
    let mut items = Vec::new();

    for (offset, reg) in regs {
        let fields = fields_by_offset.remove(&offset);
        items.push(BlockItem {
            name: reg.name.clone(),
            description: reg.description.clone(),
            array: None,
            byte_offset: offset,
            inner: BlockItemInner::Register(Register {
                access: reg.access,
                bit_size: 32,
                fieldset: fields.is_some().then(|| reg.name.clone()),
            }),
        });

        if let Some(fields) = fields {
            let mut names = BTreeSet::new();
            for f in &fields {
                ensure!(names.insert(&f.name), "{}: duplicate field {}", reg.name, f.name);
            }
            let fieldset = FieldSet {
                extends: None,
                description: reg.description,
                bit_size: 32,
                fields,
            };
            ir.fieldsets.insert(reg.name, fieldset);
        }
    }

    let block = Block {
        extends: None,
        description: Some("Video encoder.".to_string()),
        items,
    };
    ir.blocks.insert("VENC".to_string(), block);

    chiptool::transform::sort::Sort {}.run(&mut ir)?;
    Ok(ir)
}

fn main() -> Result<()> {
    let regs = read_svd()?;
    let reg_count = regs.len();

    let drop = RegexSet::new(DROP)?;
    let mut dropped = BTreeSet::new();
    let mut fields_by_offset: BTreeMap<u32, Vec<Field>> = BTreeMap::new();
    for f in read_tables()? {
        if drop.is_match(&f.name) || !regs.contains_key(&f.offset) {
            dropped.insert(f.name);
        } else {
            fields_by_offset.entry(f.offset).or_default().push(f.into_field()?);
        }
    }

    let ir = build_ir(regs, fields_by_offset)?;
    std::fs::write(OUTPUT, serde_yaml::to_string(&ir)?)?;

    println!(
        "wrote {OUTPUT}: {reg_count} registers, {} with fields, {} fields dropped (not for N6 or in a reserved register)",
        ir.fieldsets.len(),
        dropped.len()
    );
    Ok(())
}
