//! End-to-end suite su fixture sintetiche FFmpeg (nessun contenuto
//! protetto): scan -> frame player -> timeline editor -> export
//! verificato ffprobe; convertitore batch e MetaFix dal core;
//! roundtrip preset/manifest JSON con report licenze e risoluzione
//! file. Se ffmpeg/ffprobe mancano il test si dichiara saltato;
//! ExifTool assente salta solo la parte pulizia (dichiarato).

use std::path::Path;
use std::process::Command;

use core_media::editor::{EditorProject, ExportPreset, export_with_progress};
use core_media::player::{AudioTap, PlayerEngine};
use core_media::preset::PresetSpec;
use core_media::suite;

fn tool_ok(name: &str) -> bool {
    // ExifTool usa -ver, FFmpeg/ffprobe -version.
    Command::new(name)
        .arg(if name == "exiftool" {
            "-ver"
        } else {
            "-version"
        })
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn encoder_ok(name: &str) -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(name))
        .unwrap_or(false)
}

fn run_ffmpeg(args: &[&str], out: &Path) {
    let status = Command::new("ffmpeg").args(args).arg(out).status().unwrap();
    assert!(status.success(), "fixture {} fallita", out.display());
}

#[test]
fn end_to_end_suite_su_fixture_sintetiche() {
    if !tool_ok("ffmpeg") || !tool_ok("ffprobe") {
        eprintln!("SALTATO: ffmpeg/ffprobe assenti in questo ambiente");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ancora-suite-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let media = dir.join("media");
    std::fs::create_dir_all(&media).unwrap();

    // Fixture: video rosso/verde 2 s con tono, audio, immagine.
    let video = media.join("video.mp4");
    run_ffmpeg(
        &[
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
            "sine=frequency=440:d=2",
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
        &video,
    );
    let audio = media.join("audio.wav");
    run_ffmpeg(
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=660:d=2",
            "-c:a",
            "pcm_s16le",
        ],
        &audio,
    );
    let image = media.join("foto.png");
    run_ffmpeg(
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=cyan:s=320x240:d=1",
            "-frames:v",
            "1",
        ],
        &image,
    );

    // 1. Scan cartella (Libreria).
    let assets = core_media::scan::scan(&media).unwrap();
    assert_eq!(assets.len(), 3, "scan: {assets:?}");

    // 2. Player: frame reale a 1,5 s = segmento verde.
    let mut engine = PlayerEngine::new(AudioTap::new(), 48_000, false);
    let info = engine.open(&video).unwrap().clone();
    assert!(info.has_video && info.has_audio);
    let still = engine.still_frame(1.5).expect("frame player");
    let (r, g, b) = (still.rgba[0], still.rgba[1], still.rgba[2]);
    assert!(g > 100 && g > r && g > b, "atteso verde r={r} g={g} b={b}");
    drop(engine);

    // 3. Timeline editor -> export -> verifica ffprobe.
    let clip = core_media::editor::clip_info(&video).unwrap();
    let mut project = EditorProject::new("e2e");
    project
        .add_clip(&video, clip.duration_secs, clip.has_audio)
        .unwrap();
    project.set_trim(0, 0.25, 1.75).unwrap();
    let music = core_media::editor::clip_info(&audio).unwrap();
    project
        .set_audio_track(&audio, music.duration_secs)
        .unwrap();
    let exported = dir.join("export.mp4");
    let mut last_progress = 0.0;
    export_with_progress(
        &project,
        ExportPreset::Social720p,
        &exported,
        None,
        &mut |p| last_progress = p,
    )
    .unwrap();
    assert_eq!(last_progress, 1.0);
    let probed = core_media::probe(&exported).unwrap();
    let duration = probed.duration_secs().unwrap();
    assert!((duration - 1.5).abs() < 0.35, "durata export {duration}");
    let v = probed.video_stream().expect("video export");
    assert_eq!(v.codec_name.as_deref(), Some("h264"));
    assert_eq!((v.width, v.height), (Some(1280), Some(720)));

    // 4. Convertitore batch dal core: remux + social in destinazione,
    //    un input rotto non interrompe gli altri.
    let out_dir = dir.join("convertiti");
    std::fs::create_dir_all(&out_dir).unwrap();
    let broken = media.join("rotto.mp4");
    std::fs::write(&broken, b"non un video").unwrap();
    let inputs = vec![video.clone(), broken.clone()];
    let mut progress_seen = Vec::new();
    let report = suite::convert_batch(
        &inputs,
        &PresetSpec::builtin("remux").unwrap(),
        Some(&out_dir),
        false,
        &mut |done, total, _| progress_seen.push((done, total)),
    );
    assert_eq!(report.ok_count(), 1, "remux: {:?}", report.lines());
    assert_eq!(report.err_count(), 1);
    assert_eq!(progress_seen.last(), Some(&(2, 2)));
    assert!(out_dir.join("video.mkv").is_file());
    // Senza overwrite il secondo giro fallisce per-file, non sovrascrive.
    let again = suite::convert_batch(
        std::slice::from_ref(&video),
        &PresetSpec::builtin("remux").unwrap(),
        Some(&out_dir),
        false,
        &mut |_, _, _| {},
    );
    assert_eq!(
        again.err_count(),
        1,
        "overwrite non confermato: {:?}",
        again.lines()
    );

    let social = suite::convert_batch(
        std::slice::from_ref(&video),
        &PresetSpec::builtin("social").unwrap(),
        Some(&out_dir),
        false,
        &mut |_, _, _| {},
    );
    assert_eq!(social.ok_count(), 1, "social: {:?}", social.lines());
    let social_probe = core_media::probe(&out_dir.join("video.mp4")).unwrap();
    assert_eq!(
        social_probe.video_stream().unwrap().codec_name.as_deref(),
        Some("h264")
    );
    if encoder_ok("libsvtav1") && encoder_ok("libopus") {
        let av1 = suite::convert_batch(
            std::slice::from_ref(&video),
            &PresetSpec::builtin("av1").unwrap(),
            Some(&out_dir),
            false,
            &mut |_, _, _| {},
        );
        assert_eq!(av1.ok_count(), 1, "av1: {:?}", av1.lines());
        let av1_probe = core_media::probe(&out_dir.join("video.webm")).unwrap();
        assert_eq!(
            av1_probe.video_stream().unwrap().codec_name.as_deref(),
            Some("av1")
        );
    } else {
        eprintln!("SALTATO AV1: encoder libsvtav1/libopus assenti");
    }

    // 5. MetaFix dal core: GPS rimosso, backup .orig presente.
    if tool_ok("exiftool") {
        let photo = dir.join("con-gps.jpg");
        run_ffmpeg(
            &[
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=magenta:s=160x120:d=1",
                "-frames:v",
                "1",
            ],
            &photo,
        );
        let set = Command::new("exiftool")
            .args([
                "-overwrite_original",
                "-GPSLatitude=45.4642",
                "-GPSLatitudeRef=N",
                "-GPSLongitude=9.19",
                "-GPSLongitudeRef=E",
                "-Comment=segreto",
            ])
            .arg(&photo)
            .status()
            .unwrap();
        assert!(set.success(), "impostazione GPS fixture fallita");
        let cleaned = suite::clean_batch(std::slice::from_ref(&photo), &mut |_, _, _| {});
        assert_eq!(cleaned.ok_count(), 1, "clean: {:?}", cleaned.lines());
        let backup = core_media::metafix::backup_path(&photo);
        assert!(backup.is_file(), "backup .orig assente");
        let tags = Command::new("exiftool")
            .args(["-s", "-s", "-s", "-GPSLatitude", "-Comment"])
            .arg(&photo)
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&tags.stdout).trim().is_empty(),
            "GPS/commento non rimossi: {}",
            String::from_utf8_lossy(&tags.stdout)
        );
        // Il backup conserva l'originale con GPS.
        let backup_tags = Command::new("exiftool")
            .args(["-s", "-s", "-s", "-GPSLatitude"])
            .arg(&backup)
            .output()
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&backup_tags.stdout)
                .trim()
                .is_empty()
        );
    } else {
        eprintln!("SALTATO MetaFix: exiftool assente in questo ambiente");
    }

    // 6. Preset JSON roundtrip su file + uso del preset importato.
    let preset_file = dir.join("preset-social.json");
    let spec = PresetSpec::builtin("social").unwrap();
    suite::save_preset_file(&spec, &preset_file, false).unwrap();
    assert!(suite::save_preset_file(&spec, &preset_file, false).is_err());
    let imported = suite::load_preset_file(&preset_file).unwrap();
    assert_eq!(imported, spec);
    let via_imported = suite::convert_batch(
        std::slice::from_ref(&audio),
        &imported,
        Some(&out_dir),
        false,
        &mut |_, _, _| {},
    );
    assert_eq!(
        via_imported.ok_count(),
        1,
        "preset importato: {:?}",
        via_imported.lines()
    );

    // 7. Manifest roundtrip: percorsi relativi, report licenze
    //    mancanti, risoluzione file accanto al JSON.
    let manifest = suite::manifest_from_assets("e2e", &assets, Some(&media));
    assert!(manifest.assets.iter().all(|a| !a.path.contains('\\')));
    assert!(
        manifest
            .assets
            .iter()
            .all(|a| Path::new(&a.path).is_relative())
    );
    let manifest_file = media.join("manifest.json");
    suite::save_manifest_file(&manifest, &manifest_file, false).unwrap();
    let loaded = suite::load_manifest_file(&manifest_file).unwrap();
    assert_eq!(loaded, manifest);
    let report = suite::manifest_report(&loaded);
    assert_eq!(report.total, 3);
    assert_eq!(report.unlicensed.len(), 3);
    assert!(
        report
            .lines()
            .iter()
            .any(|l| l.contains("Licenze mancanti"))
    );
    let (found, missing) = suite::resolve_manifest_assets(&loaded, &media);
    assert_eq!(found.len(), 3);
    assert!(missing.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
