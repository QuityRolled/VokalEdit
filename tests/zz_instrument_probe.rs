// Temporary timing probe; deleted after use.
#[test]
fn probe() {
    use rynthv::synthesis::instruments as ins;
    let settings = rynthv::synthesis::settings::SynthesisSettings::load().unwrap().instruments;
    let root = std::path::PathBuf::from(r"C:\Users\ThinkBook\AppData\Roaming\Dreamtonics\Instrument X\databases");
    let catalog = ins::scan_directory(root, settings.accept_any_v4_signature).unwrap();
    let entry = catalog.entries.iter().find(|e| e.selection.database_id.starts_with("98debb47")).or(catalog.entries.first()).unwrap();
    println!("ENTRY {} mics {:?}", entry.name, entry.microphones);
    let base = entry.pitch_range.map_or(60, |r| (r[0] + r[1]) / 2) as f64;
    let notes: Vec<serde_json::Value> = (0..16).map(|i| serde_json::json!({
        "start": 20 + i * 60, "length": 55, "pitch": base + [0.,2.,4.,5.,7.,5.,4.,2.][i % 8],
        "dynamic": 0.6, "linked_before": false, "linked_after": false
    })).collect();
    for round in 0..2 {
        let t = std::time::Instant::now();
        let pcm = ins::preview(entry, notes.clone(), &settings).unwrap();
        let total = t.elapsed().as_secs_f64();
        let mut report = ins::probe_report();
        report.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap());
        let ops: f64 = report.iter().filter(|r| r.0.starts_with("op")).map(|r| r.2).sum();
        println!("ROUND {round} total {total:.3}s pcm {} samples ops-sum {ops:.3}s", pcm.len());
        for (k, n, s) in report.iter().filter(|r| !r.0.starts_with("op")) { println!("  {k}: {n} calls {s:.3}s"); }
        for (k, n, s) in report.iter().filter(|r| r.0.starts_with("op")).take(25) { println!("  {s:.3}s {n}x {k}"); }
    }
}
