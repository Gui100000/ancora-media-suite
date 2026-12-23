use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("inspect") if args.len() == 2 => match core_media::probe(Path::new(&args[1])) {
            Ok(p) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "format": p.format.format_name,
                        "duration_secs": p.duration_secs(),
                        "streams": p.streams.len(),
                        "video": p.video_stream().map(|v| serde_json::json!({
                            "codec": v.codec_name, "width": v.width, "height": v.height
                        })),
                    }))
                    .unwrap()
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("errore: {e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("uso: ancora-cli inspect <file-media>");
            ExitCode::FAILURE
        }
    }
}
