//! make_uf2 FIRMWARE.elf OUT.uf2
//!
//! Turns the USB key device's firmware (an RP2040 ELF file) into a UF2 file, the format the
//! RP2040's boot drive takes: hold BOOT while plugging the board in, then copy the file onto the
//! RPI-RP2 drive. No dependencies, so it builds with the app.

use std::collections::BTreeMap;

const FLASH: std::ops::Range<u32> = 0x1000_0000..0x1100_0000;
const FAMILY_RP2040: u32 = 0xE48B_FF56;

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Flash contents by 256-byte page.
fn flash_pages(elf: &[u8]) -> Result<BTreeMap<u32, [u8; 256]>, String> {
    if elf.len() < 52 || &elf[..4] != b"\x7fELF" || elf[4] != 1 || elf[5] != 1 {
        return Err("not a 32-bit little-endian ELF file".into());
    }
    let (phoff, phentsize, phnum) = (u32le(elf, 0x1C) as usize, u16le(elf, 0x2A) as usize, u16le(elf, 0x2C) as usize);
    let mut pages: BTreeMap<u32, [u8; 256]> = BTreeMap::new();
    for k in 0..phnum {
        let h = phoff + k * phentsize;
        let (ptype, offset, paddr, filesz) = (u32le(elf, h), u32le(elf, h + 4) as usize, u32le(elf, h + 12), u32le(elf, h + 16) as usize);
        if ptype != 1 || filesz == 0 {
            continue;
        }
        if !FLASH.contains(&paddr) || !FLASH.contains(&(paddr + filesz as u32 - 1)) {
            return Err(format!("segment at 0x{paddr:08X} ({filesz} bytes) is outside flash"));
        }
        let data = elf.get(offset..offset + filesz).ok_or("segment past the end of the file")?;
        for (i, &b) in data.iter().enumerate() {
            let a = paddr + i as u32;
            pages.entry(a & !0xFF).or_insert([0u8; 256])[(a & 0xFF) as usize] = b;
        }
    }
    if !pages.contains_key(&FLASH.start) {
        return Err("nothing at the start of flash: the second-stage bootloader is missing".into());
    }
    Ok(pages)
}

fn uf2(pages: &BTreeMap<u32, [u8; 256]>) -> Vec<u8> {
    let n = pages.len() as u32;
    let mut out = Vec::with_capacity(pages.len() * 512);
    for (i, (addr, data)) in pages.iter().enumerate() {
        let mut b = [0u8; 512];
        for (o, v) in [(0, 0x0A32_4655u32), (4, 0x9E5D_5157), (8, 0x0000_2000), (12, *addr), (16, 256), (20, i as u32), (24, n), (28, FAMILY_RP2040)] {
            b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        b[32..288].copy_from_slice(data);
        b[508..512].copy_from_slice(&0x0AB1_6F30u32.to_le_bytes());
        out.extend_from_slice(&b);
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [elf, out] = args.as_slice() else {
        eprintln!("usage: make_uf2 FIRMWARE.elf OUT.uf2");
        std::process::exit(2);
    };
    let bytes = std::fs::read(elf).unwrap_or_else(|e| panic!("reading {elf}: {e}"));
    let pages = flash_pages(&bytes).unwrap_or_else(|e| panic!("{elf}: {e}"));
    let first = pages.keys().next().unwrap();
    let last = pages.keys().last().unwrap() + 256;
    std::fs::write(out, uf2(&pages)).unwrap_or_else(|e| panic!("writing {out}: {e}"));
    println!("{out}: {} blocks, flash 0x{first:08X}..0x{last:08X} ({:.1} KB)", pages.len(), (last - first) as f64 / 1024.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal ELF with one loadable segment.
    fn elf(paddr: u32, data: &[u8]) -> Vec<u8> {
        let mut e = vec![0u8; 52 + 32];
        e[..6].copy_from_slice(b"\x7fELF\x01\x01");
        e[0x1C..0x20].copy_from_slice(&52u32.to_le_bytes());
        e[0x2A..0x2C].copy_from_slice(&32u16.to_le_bytes());
        e[0x2C..0x2E].copy_from_slice(&1u16.to_le_bytes());
        let h = 52;
        e[h..h + 4].copy_from_slice(&1u32.to_le_bytes());
        e[h + 4..h + 8].copy_from_slice(&(84u32).to_le_bytes());
        e[h + 12..h + 16].copy_from_slice(&paddr.to_le_bytes());
        e[h + 16..h + 20].copy_from_slice(&(data.len() as u32).to_le_bytes());
        e.extend_from_slice(data);
        e
    }

    #[test]
    fn pages_and_blocks() {
        let data: Vec<u8> = (0..300u32).map(|i| i as u8).collect();
        let p = flash_pages(&elf(0x1000_0000, &data)).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(p[&0x1000_0100][43], (256 + 43) as u8);
        let u = uf2(&p);
        assert_eq!(u.len(), 1024);
        assert_eq!(u32le(&u, 512 + 12), 0x1000_0100);
        assert_eq!(u32le(&u, 512 + 24), 2);
        assert!(flash_pages(&elf(0x2000_0000, &data)).is_err());
        assert!(flash_pages(&elf(0x1000_0400, &data)).is_err());
    }
}
