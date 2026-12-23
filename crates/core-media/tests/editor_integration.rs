//! Integrazione editor su fixture sintetiche FFmpeg: 2 clip con trim,
//! split al playhead, testo clip+globale (drawtext, font di sistema),
//! traccia audio separata mixata, export 720p reale verificato con
//! ffprobe (durata/codec/dimensioni) e pixel del testo nel frame.
//! Se ffmpeg/ffprobe mancano il test si dichiara saltato; in CI Linux
//! (job test) e Windows (job visual, sidecar pinnato) deve girare vero.

use std::path::{Path, PathBuf};
use std::process::Command;

use core_media::editor::{
    EditorProject, ExportPreset, TextOverlay, TextPosition, export_with_progress, find_font,
};

fn tool_ok(name: &str) -> bool {
    Command::new(name)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn run_ffmpeg(args: &[&str], out: &Path) {
    let status = Command::new("ffmpeg").args(args).arg(out).status().unwrap();
    assert!(status.success(), "fixture {} fallita", out.display());
}

/// Conta pixel quasi bianchi nella meta' inferiore del frame a `secs`:
/// prova che il testo globale bianco e' davvero disegnato sull'export.
fn white_pixels_bottom(file: &Path, secs: f64) -> usize {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-ss", &format!("{secs:.2}"), "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale=320:180",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "estrazione frame export fallita");
    let (w, h) = (320usize, 180usize);
    assert!(out.stdout.len() >= w * h * 3, "frame export incompleto");
    let mut count = 0;
    for y in h / 2..h {
        for x in 0..w {
            let i = (y * w + x) * 3;
            let (r, g, b) = (out.stdout[i], out.stdout[i + 1], out.stdout[i + 2]);
            if r > 200 && g > 200 && b > 200 {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn export_editor_reale_con_testo_e_audio() {
    if !tool_ok("ffmpeg") || !tool_ok("ffprobe") {
        eprintln!("SALTATO: ffmpeg/ffprobe assenti in questo ambiente");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ancora-editor-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let clip_a: PathBuf = dir.join("a.mp4");
    let clip_b: PathBuf = dir.join("b.mp4");
    let music: PathBuf = dir.join("musica.wav");
    // A: rosso 0-2, verde 2-4 + tono; B: blu 3 s + tono; musica 6 s.
    run_ffmpeg(
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=red:s=320x180:d=2:r=10",
            "-f",
            "lavfi",
            "-i",
            "color=green:s=320x180:d=2:r=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:d=4",
            "-filter_complex",
            "[0][1]concat=n=2:v=1:a=0[v]",
            "-map",
            "[v]",
            "-map",
            "2:a",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ],
        &clip_a,
    );
    run_ffmpeg(
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=blue:s=320x180:d=3:r=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=550:d=3",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
        &clip_b,
    );
    run_ffmpeg(
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=660:d=6",
            "-c:a",
            "pcm_s16le",
        ],
        &music,
    );

    let info_a = core_media::editor::clip_info(&clip_a).unwrap();
    let info_b = core_media::editor::clip_info(&clip_b).unwrap();
    let mut project = EditorProject::new("integrazione");
    project
        .add_clip(&clip_a, info_a.duration_secs, info_a.has_audio)
        .unwrap();
    project
        .add_clip(&clip_b, info_b.duration_secs, info_b.has_audio)
        .unwrap();
    project.set_trim(0, 0.5, 2.5).unwrap(); // 2 s (rosso+verde)
    project.set_trim(1, 0.0, 2.0).unwrap(); // 2 s blu
    project.split_at_timeline(1.0).unwrap(); // 3 segmenti, totale 4 s
    assert_eq!(project.clips.len(), 3);
    assert!((project.total_duration_secs() - 4.0).abs() < 1e-9);
    project.clips[0].volume = 0.5;
    project.clips[2].text = Some(TextOverlay {
        text: "Clip blu".into(),
        position: TextPosition::Top,
        size_px: 72,
        color_hex: "FFD400".into(),
    });
    project.global_text = Some(TextOverlay {
        text: "Ancora Media Suite".into(),
        position: TextPosition::Bottom,
        size_px: 72,
        color_hex: "FFFFFF".into(),
    });
    let music_info = core_media::editor::clip_info(&music).unwrap();
    project
        .set_audio_track(&music, music_info.duration_secs)
        .unwrap();
    project.audio.as_mut().unwrap().volume = 0.25;

    // Progetto JSON: roundtrip su disco prima dell'export.
    let project_file = dir.join("progetto.json");
    project.save_to(&project_file).unwrap();
    let project = EditorProject::load_from(&project_file).unwrap();

    let font = find_font();
    if font.is_none() {
        // Piattaforma senza font noto: dichiarato, non silenzioso. In CI
        // Linux (fonts-dejavu) e Windows (Arial) il font deve esserci.
        eprintln!("SALTATO TESTO: nessun font di sistema trovato");
        return;
    }
    let output = dir.join("export.mp4");
    let mut progress_values: Vec<f64> = Vec::new();
    let plan = export_with_progress(
        &project,
        ExportPreset::Social720p,
        &output,
        font.as_deref(),
        &mut |p| progress_values.push(p),
    )
    .unwrap();
    assert!(plan.display_command.contains("drawtext"));
    assert!(plan.display_command.contains("amix"));
    assert_eq!(progress_values.last(), Some(&1.0));
    assert!(output.is_file() && std::fs::metadata(&output).unwrap().len() > 10_000);

    let probed = core_media::probe(&output).unwrap();
    let duration = probed.duration_secs().unwrap();
    assert!(
        (duration - 4.0).abs() < 0.35,
        "durata export {duration} attesa ~4.0"
    );
    let video = probed.video_stream().expect("stream video export");
    assert_eq!(video.codec_name.as_deref(), Some("h264"));
    assert_eq!((video.width, video.height), (Some(1280), Some(720)));
    let audio = probed
        .streams
        .iter()
        .find(|s| s.codec_type == "audio")
        .expect("stream audio export");
    assert_eq!(audio.codec_name.as_deref(), Some("aac"));

    // Testo globale bianco davvero nel frame (segmento blu a 3 s).
    let whites = white_pixels_bottom(&output, 3.0);
    assert!(
        whites > 50,
        "testo drawtext non visibile nel frame export: {whites} pixel bianchi"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
