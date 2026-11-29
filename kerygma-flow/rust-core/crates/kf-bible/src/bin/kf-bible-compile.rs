use std::env;

use kf_bible::compiler::compile_rvr_json_to_kfb;
use kf_bible::BibleStore;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: kf-bible-compile <input_es_rvr.json> <output.kfb> [translation]");
        std::process::exit(1);
    }
    let input = &args[1];
    let output = &args[2];
    let translation = args.get(3).map(String::as_str).unwrap_or("RVR");

    let count = compile_rvr_json_to_kfb(input, output, translation)
        .expect("Failed to compile .kfb");
    let store = BibleStore::open(output).expect("Failed to verify compiled .kfb");
    println!(
        "✅ Compiled {} verses ({}) -> {} (verified zero-copy mmap)",
        count,
        store.translation(),
        output
    );
}
