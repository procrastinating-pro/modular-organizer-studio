//! Eksport binarnego STL.

use crate::geometry::Mesh;
use std::io::{BufWriter, Write};
use std::path::Path;

pub fn write_binary(mesh: &Mesh, path: &Path, name: &str) -> std::io::Result<()> {
    let f = std::fs::File::create(path)?;
    let mut w = BufWriter::new(f);
    let mut header = [0u8; 80];
    let text = format!("Modular Organizer Studio :: {name}");
    let n = text.len().min(80);
    header[..n].copy_from_slice(&text.as_bytes()[..n]);
    w.write_all(&header)?;
    w.write_all(&(mesh.tris.len() as u32).to_le_bytes())?;
    for t in &mesh.tris {
        for v in Mesh::normal(t).iter().chain(t.iter().flatten()) {
            w.write_all(&v.to_le_bytes())?;
        }
        w.write_all(&0u16.to_le_bytes())?;
    }
    w.flush()
}
