//! Decode a llama.cpp /completion reply (JSON, with "tokens") from Maya1
//! into a WAV: `cargo run --release -p rbsync_maya --example say -- <reply.json> <pytorch_model.bin> <out.wav>`
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let reply: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let tokens: Vec<i64> = reply["tokens"].as_array().unwrap().iter().filter_map(|t| t.as_i64()).collect();
    let frames = rbsync_maya::frames(&tokens).expect("speech codes");
    let d = rbsync_maya::Decoder::load(std::path::Path::new(&a[2])).unwrap();
    let t = std::time::Instant::now();
    let audio = d.decode(&frames).unwrap();
    println!("{} frames, {:.1} s of audio, decoded in {:?}", frames.len(), audio.len() as f32 / rbsync_maya::RATE as f32, t.elapsed());
    std::fs::write(&a[3], rbsync_maya::wav(&audio, rbsync_maya::RATE)).unwrap();
}
