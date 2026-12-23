//! Integrazione player su file sintetico FFmpeg (nessun contenuto
//! protetto). Se ffmpeg/ffprobe mancano (es. runner Windows del job
//! test), il test si dichiara saltato invece di fallire: il percorso
//! reale con sidecar pinnato e' coperto dai job visual.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use core_media::player::{AudioTap, PlayerEngine};

fn tool_ok(name: &str) -> bool {
    Command::new(name)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[test]
fn player_su_file_sintetico() {
    if !tool_ok("ffmpeg") || !tool_ok("ffprobe") {
        eprintln!("SALTATO: ffmpeg/ffprobe assenti in questo ambiente");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ancora-player-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file: PathBuf = dir.join("sintetico.mp4");
    // 3 s: rosso 0-1, verde 1-2, blu 2-3 + tono 440 Hz.
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=red:s=320x180:d=1:r=10",
            "-f",
            "lavfi",
            "-i",
            "color=green:s=320x180:d=1:r=10",
            "-f",
            "lavfi",
            "-i",
            "color=blue:s=320x180:d=1:r=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:d=3",
            "-filter_complex",
            "[0][1][2]concat=n=3:v=1:a=0[v]",
            "-map",
            "[v]",
            "-map",
            "3:a",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&file)
        .status()
        .unwrap();
    assert!(status.success(), "generazione fixture fallita");

    // Nessun device audio: wall clock, niente crash.
    let tap = AudioTap::new();
    let mut engine = PlayerEngine::new(tap.clone(), 48_000, false);
    let info = engine.open(&file).unwrap().clone();
    assert!(info.has_video && info.has_audio);
    assert!(
        (info.duration_secs - 3.0).abs() < 0.2,
        "durata {}",
        info.duration_secs
    );
    assert!(!engine.audio_clock());

    // Still frame a 1.5 s = segmento verde.
    let still = engine.still_frame(1.5).expect("still frame");
    assert_eq!((still.width, still.height), (320, 180));
    let (r, g, b) = (still.rgba[0], still.rgba[1], still.rgba[2]);
    assert!(
        g > 100 && g > r && g > b,
        "atteso verde, ottenuto r={r} g={g} b={b}"
    );

    // Riproduzione reale: frame dal pipe + PCM nel ring buffer.
    engine.play().unwrap();
    assert!(engine.state.playing);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut frames = 0;
    while Instant::now() < deadline && frames < 3 {
        if engine.poll_frame().is_some() {
            frames += 1;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(frames >= 1, "nessun frame dal sidecar video");
    // Il PCM arriva nel tap anche senza device (consumatore assente).
    let mut out = [0.0f32; 960];
    tap.fill(&mut out, 2);
    assert!(tap.consumed_frames() > 0, "nessun PCM dal sidecar audio");

    // Seek in riproduzione (restart sidecar) e pausa pulita.
    engine.seek_to(2.5).unwrap();
    assert!((engine.position() - 2.5).abs() < 0.3);
    engine.set_speed(2.0).unwrap();
    engine.pause();
    assert!(!engine.state.playing);
    let pos = engine.position();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(engine.position(), pos, "in pausa la posizione non avanza");

    drop(engine);
    let _ = std::fs::remove_dir_all(&dir);
}
