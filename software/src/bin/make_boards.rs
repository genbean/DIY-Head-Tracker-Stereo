//! Writes the printable calibration boards (A4 and Letter PDF, 300 dpi PNG) into a folder.
//! Usage: make_boards OUT_DIR

use stereo_headtracker::calib::BoardSpec;

fn main() -> anyhow::Result<()> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "boards".into()));
    std::fs::create_dir_all(&out)?;
    let s = BoardSpec::default();
    s.write_pdf(&out.join("Calibration board (A4).pdf"), 297.0, 210.0, "A4 landscape")?;
    s.write_pdf(&out.join("Calibration board (US Letter).pdf"), 279.4, 215.9, "US Letter landscape")?;
    s.write_png(&out.join("Calibration board 300dpi.png"), 300.0, 10.0)?;
    println!("wrote boards to {}", out.display());
    Ok(())
}
