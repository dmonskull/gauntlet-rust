//! Lists the objects of model files whose submeshes draw a binding with no
//! texture of its own (dev tool): missing, or carrying the load-time
//! "untextured" bit 0x100. Those get their picture elsewhere at run time,
//! from a flipbook whose frames are found by name (in `WEAPONS`).
//!
//! ```text
//! cargo run -p gdl-formats --example notex -- <objects.ngc>...
//! ```
fn main() {
    for path in std::env::args().skip(1) {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let Ok(model) = gdl_formats::ModelFile::parse(&bytes) else {
            println!("{path}: doesn't parse");
            continue;
        };
        for o in &model.objects {
            let bad: Vec<String> = o
                .submeshes
                .iter()
                .filter(|s| model.bindings.get(s.descriptor.texture as usize).is_none_or(|b| b.flags_raw & 0x100 != 0 || !b.is_textured()))
                .map(|s| {
                    let t = s.descriptor.texture;
                    let name = model.texture_names.iter().find(|n| n.binding == t).map_or("", |n| n.name.as_str());
                    format!("{t} {name}")
                })
                .collect();
            if !bad.is_empty() {
                println!("{path}: {} ({} of {} submeshes, textures {})", o.name, bad.len(), o.submeshes.len(), bad.join(","));
            }
        }
    }
}
