//! Lists the objects of model files whose submeshes name a texture their
//! own file doesn't bind (dev tool): the parts that must get a texture from
//! elsewhere (another bank, or the effects system at run time).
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
                .filter(|s| model.bindings.get(s.descriptor.texture as usize).is_none())
                .map(|s| format!("{}", s.descriptor.texture))
                .collect();
            if !bad.is_empty() {
                println!("{path}: {} ({} of {} submeshes, textures {})", o.name, bad.len(), o.submeshes.len(), bad.join(","));
            }
        }
    }
}
