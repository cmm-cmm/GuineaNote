//! Stage timings of opening a ~10 MiB file, to compare platforms.
//!     cargo run --release -p guinea-io --example open_stages
use guinea_core::Document;
use sha2::{Digest, Sha256};
use std::io::{BufReader, Cursor, Read};
use std::time::Instant;

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e3
}

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("corpus.rs");
    let mut text = String::new();
    let mut n = 0u64;
    while text.len() < 10 * 1024 * 1024 {
        n += 1;
        text.push_str(&format!("    let việt_{n} = tính({n}); // e\u{301} 👩‍💻\r\n"));
    }
    std::fs::write(&path, &text).unwrap();
    println!("corpus {} bytes", text.len());
    // A freshly written file (as after every save) against one already read.
    for run in 0..4 {
        std::fs::write(&path, &text).unwrap();
        let t = Instant::now();
        let fresh = guinea_io::open(&path, false, u64::MAX).unwrap();
        let fresh_ms = ms(t);
        drop(fresh);
        let t = Instant::now();
        let again = guinea_io::open(&path, false, u64::MAX).unwrap();
        let again_ms = ms(t);
        drop(again);
        println!(
            "fresh {run}: open just-written file {fresh_ms:.1} ms, same file again {again_ms:.1} ms"
        );
    }
    for run in 0..5 {
        let t = Instant::now();
        let bytes = std::fs::read(&path).unwrap();
        let read = ms(t);
        let t = Instant::now();
        let nul = bytes.contains(&0);
        let nul_scan = ms(t);
        let t = Instant::now();
        let utf8 = std::str::from_utf8(&bytes).is_ok();
        let from_utf8 = ms(t);
        let t = Instant::now();
        let doc = Document::from_utf8_reader(&mut Cursor::new(&bytes)).unwrap();
        let rope_memory = ms(t);
        drop(doc);
        let t = Instant::now();
        let file = std::fs::File::open(&path).unwrap();
        let doc =
            Document::from_utf8_reader(&mut BufReader::with_capacity(64 * 1024, file)).unwrap();
        let rope_file = ms(t);
        let t = Instant::now();
        drop(doc);
        let drop_doc = ms(t);
        let t = Instant::now();
        let digest = Sha256::digest(&bytes);
        let sha = ms(t);
        let t = Instant::now();
        let mut file = std::fs::File::open(&path).unwrap();
        let mut sink = vec![0u8; 64 * 1024];
        while file.read(&mut sink).unwrap() > 0 {}
        let read_64k = ms(t);
        let t = Instant::now();
        let document = guinea_io::open(&path, false, u64::MAX).unwrap();
        let open = ms(t);
        let t = Instant::now();
        drop(document);
        let drop_open = ms(t);
        println!(
            "run {run}: read {read:.1} | 64K reads {read_64k:.1} | nul {nul_scan:.1} | utf8 {from_utf8:.1} | rope(mem) {rope_memory:.1} | rope(file) {rope_file:.1} | drop {drop_doc:.1} | sha256 {sha:.1} | guinea_io::open {open:.1} (drop {drop_open:.1}) [{nul} {utf8} {}]",
            digest[0]
        );
    }
}
