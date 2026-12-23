use std::path::Path;
use std::process::ExitCode;

use core_media::convert::{Preset, convert};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = |r: Result<String, core_media::MediaError>| match r {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("errore: {e}");
            ExitCode::FAILURE
        }
    };
    match args.first().map(String::as_str) {
        Some("inspect") if args.len() == 2 => {
            run(core_media::probe(Path::new(&args[1])).map(|p| {
                serde_json::to_string_pretty(&serde_json::json!({
                    "format": p.format.format_name,
                    "duration_secs": p.duration_secs(),
                    "streams": p.streams.len(),
                    "video": p.video_stream().map(|v| serde_json::json!({
                        "codec": v.codec_name, "width": v.width, "height": v.height
                    })),
                }))
                .unwrap()
            }))
        }
        Some("convert") if args.len() == 3 => {
            let preset = match args[2].as_str() {
                "remux" => Preset::Remux,
                "av1" => Preset::Av1Opus,
                "social" => Preset::SocialMp4,
                _ => {
                    eprintln!("preset: remux | av1 | social");
                    return ExitCode::FAILURE;
                }
            };
            run(convert(Path::new(&args[1]), preset, None, false)
                .map(|o| format!("creato {}", o.display())))
        }
        Some("clean") if args.len() == 2 => {
            run(core_media::metafix::social_clean(Path::new(&args[1]))
                .map(|b| format!("pulito, backup {}", b.display())))
        }
        Some("scan") if args.len() == 2 => match core_media::scan::scan(Path::new(&args[1])) {
            Ok(assets) => {
                for a in &assets {
                    println!("{:?}\t{}\t{}", a.kind, a.size_bytes, a.path.display());
                }
                println!("totale: {} asset", assets.len());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("errore: {e}");
                ExitCode::FAILURE
            }
        },
        Some("tools") => {
            for st in core_media::tools::detect_all(&core_media::tools::ToolConfig::default()) {
                match &st.version {
                    Some(v) => println!("{}\tOK\t{}", st.tool.name(), v),
                    None => println!("{}\tMANCANTE\t{}", st.tool.name(), st.missing_hint()),
                }
            }
            ExitCode::SUCCESS
        }
        Some("thumb") if args.len() == 2 => {
            let cache = std::env::temp_dir().join("ancora-media-suite-cache");
            run(
                core_media::thumb::hover_strip(Path::new(&args[1]), 320, &cache).map(|strip| {
                    strip
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n")
                }),
            )
        }
        _ => {
            eprintln!(
                "uso: ancora-cli inspect|convert <file> <remux|av1|social>|clean <file>|scan <dir>|tools|thumb <file>"
            );
            ExitCode::FAILURE
        }
    }
}
