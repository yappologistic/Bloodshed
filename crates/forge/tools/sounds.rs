//! Writes every take of every sound as a WAV file, to listen to or to measure.
//!
//! `cargo run -p bloodshed-forge --example sounds -- <folder>`

use bloodshed_forge::sound::{RATE, Sound, synth};
use std::io::Write;

fn main() {
    let folder = std::path::PathBuf::from(std::env::args().nth(1).expect("sounds <folder>"));
    std::fs::create_dir_all(&folder).expect("make the folder");
    for sound in Sound::ALL {
        for take in 0..sound.takes() {
            let samples = synth(sound, take);
            let path = folder.join(format!("{sound:?}-{take}.wav").to_lowercase());
            let bytes = samples.len() as u32 * 4;
            let mut f = std::io::BufWriter::new(std::fs::File::create(path).expect("write a take"));
            // 32-bit float, mono.
            let mut head = b"RIFF".to_vec();
            head.extend((36 + bytes).to_le_bytes());
            head.extend(b"WAVEfmt ");
            head.extend(16u32.to_le_bytes());
            head.extend(3u16.to_le_bytes());
            head.extend(1u16.to_le_bytes());
            head.extend(RATE.to_le_bytes());
            head.extend((RATE * 4).to_le_bytes());
            head.extend(4u16.to_le_bytes());
            head.extend(32u16.to_le_bytes());
            head.extend(b"data");
            head.extend(bytes.to_le_bytes());
            f.write_all(&head).unwrap();
            samples.iter().for_each(|s| f.write_all(&s.to_le_bytes()).unwrap());
        }
    }
}
