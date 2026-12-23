// Test reali su fixture sintetica generata da FFmpeg (nessun contenuto protetto).
use std::path::PathBuf;
use std::process::Command;

fn fixture() -> Option<PathBuf> {
    let dir = std::env::temp_dir().join("ancora-fixture");
    std::fs::create_dir_all(&dir).ok()?;
    let f = dir.join("synthetic.mp4");
    if !f.is_file() {
        let ok = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=30:duration=4",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-y",
            ])
            .arg(&f)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return None;
        }
    }
    Some(f)
}

#[test]
fn hover_strip_reale_e_cache() {
    let Some(f) = fixture() else { return }; // ffmpeg assente: skip
    let cache = std::env::temp_dir().join("ancora-thumb-cache");
    let strip = core_media::thumb::hover_strip(&f, 320, &cache).unwrap();
    assert_eq!(strip.len(), 5);
    for p in &strip {
        assert!(p.is_file() && std::fs::metadata(p).unwrap().len() > 0);
    }
    // Seconda chiamata: stessa cache, stessi percorsi.
    let again = core_media::thumb::hover_strip(&f, 320, &cache).unwrap();
    assert_eq!(strip, again);
}

#[test]
fn tool_manager_rileva_sidecar() {
    let all = core_media::tools::detect_all(&core_media::tools::ToolConfig::default());
    // In CI ffmpeg puo' mancare: verifichiamo solo coerenza stato/versione.
    for s in &all {
        assert_eq!(s.available(), s.version.is_some());
        if !s.available() {
            assert!(s.missing_hint().contains(s.tool.name()));
        }
    }
}
