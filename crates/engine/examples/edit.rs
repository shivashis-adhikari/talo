//! Applies a list of edits to an Office file:
//! `cargo run --example edit -- in.docx edits.json out.docx`
//! Use `new` as the input to start from a blank file.

use talo_engine::{File, Kind, Package, blank, ops::Op, prepare};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, edits, output] = args.as_slice() else { return Err("usage: edit <file or new> edits.json <output>".into()) };
    let ops: Vec<Op> = serde_json::from_slice(&std::fs::read(edits)?)?;
    let kind = match output.rsplit('.').next() {
        Some("docx") => Kind::Docx,
        Some("xlsx") => Kind::Xlsx,
        Some("pptx") => Kind::Pptx,
        _ => return Err("the output must be .docx, .xlsx or .pptx".into()),
    };
    let start = std::time::Instant::now();
    let pkg = if input == "new" { blank(kind)? } else { prepare(Package::read(&std::fs::read(input)?)?)? };
    let mut file = File::open(pkg)?;
    for op in &ops {
        for c in file.apply(op, &|_| None)? {
            println!("{}: {} -> {}", c.place, c.before, c.after);
        }
    }
    for i in file.check()? {
        println!("[{}] {}: {}", i.level, i.place, i.message);
    }
    std::fs::write(output, file.finish()?.write()?)?;
    eprintln!("done in {:?}", start.elapsed());
    Ok(())
}
