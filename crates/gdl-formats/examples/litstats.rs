//! Per level: submeshes with and without a lightmap, and their mean prelit
//! vertex colour (dev tool: which geometry the prelit halving reaches).
fn main() {
    let root = std::env::args().nth(1).expect("usage: litstats <LEVELS dir> [level...]");
    let only: Vec<String> = std::env::args().skip(2).collect();
    for name in only {
        let Ok(d) = std::fs::read(std::path::Path::new(&root).join(&name).join("objects.ngc")) else { continue };
        let m = gdl_formats::ModelFile::parse(&d).unwrap();
        let mut acc = [[0f64; 5]; 2];
        for s in m.objects.iter().flat_map(|o| &o.submeshes) {
            let k = usize::from(s.descriptor.lightmap != 0);
            acc[k][0] += 1.0;
            for v in &s.vertices {
                if let Some(c) = v.color {
                    acc[k][1] += 1.0;
                    for i in 0..3 {
                        acc[k][2 + i] += f64::from(c[i]);
                    }
                }
            }
        }
        let mut plain: Vec<String> = m
            .objects
            .iter()
            .filter(|o| o.submeshes.iter().any(|s| s.descriptor.lightmap == 0))
            .map(|o| o.name.clone())
            .collect();
        plain.dedup();
        println!("{name} without a lightmap: {}", plain.join(" "));
        for o in m.objects.iter().filter(|o| std::env::var("GREP").is_ok_and(|g| o.name.contains(&g))) {
            for s in &o.submeshes {
                let n = s.vertices.iter().filter(|v| v.color.is_some()).count();
                let mean = s.vertices.iter().filter_map(|v| v.color).fold([0u32; 3], |a, c| [a[0] + u32::from(c[0]), a[1] + u32::from(c[1]), a[2] + u32::from(c[2])]);
                let k = n.max(1) as u32;
                let b = m.bindings.get(usize::from(s.descriptor.texture));
                println!("  {} flags {:#x} tex {} fmt {:?} bflags {:#x} lightmap {} coloured {}/{} mean {},{},{}", o.name, o.flags, s.descriptor.texture, b.map(|b| b.format), b.map_or(0, |b| b.flags_raw), s.descriptor.lightmap, n, s.vertices.len(), mean[0] / k, mean[1] / k, mean[2] / k);
            }
        }
        for (k, a) in acc.iter().enumerate() {
            let n = a[1].max(1.0);
            println!("{name} lightmap={} submeshes {} coloured verts {} mean {:.0},{:.0},{:.0}", k == 1, a[0], a[1], a[2] / n, a[3] / n, a[4] / n);
        }
    }
}
