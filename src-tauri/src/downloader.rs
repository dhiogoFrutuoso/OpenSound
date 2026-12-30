use std::env;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::Client;
use scraper::{Html, Selector};
use serde_json::Value;
use tauri::ipc::Channel;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::models::{
    AudioCategory, BinaryProgressEvent, BinaryStatus, DownloadProgressEvent, MyInstantsResult,
    YouTubeDownloadRequest, YouTubeSearchResult,
};
use crate::storage;

const YT_DLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const FFMPEG_URLS: [&str; 2] = [
    "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
];
const MAX_PREVIEW_BYTES: usize = 25 * 1024 * 1024;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn http_client() -> AppResult<Client> {
    Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| AppError::Download(format!("Falha ao inicializar cliente HTTP: {e}")))
}

/// Checks `%APPDATA%\OpenSound\bin\` and system `PATH` for `yt-dlp.exe` and `ffmpeg.exe`.
pub fn check_binaries() -> AppResult<BinaryStatus> {
    let bin_dir = storage::bin_dir()?;
    let yt_dlp_path = resolve_binary_path(&bin_dir, "yt-dlp.exe");
    let ffmpeg_path = resolve_binary_path(&bin_dir, "ffmpeg.exe");

    Ok(BinaryStatus {
        yt_dlp_installed: yt_dlp_path.is_some(),
        yt_dlp_path: yt_dlp_path.map(|p| p.to_string_lossy().to_string()),
        ffmpeg_installed: ffmpeg_path.is_some(),
        ffmpeg_path: ffmpeg_path.map(|p| p.to_string_lossy().to_string()),
        bin_dir: bin_dir.to_string_lossy().to_string(),
    })
}

fn resolve_binary_path(bin_dir: &Path, exe_name: &str) -> Option<PathBuf> {
    let local = bin_dir.join(exe_name);
    if local.is_file() {
        return Some(local);
    }

    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

/// Downloads missing official Windows builds of `yt-dlp.exe` and `ffmpeg.exe`
/// straight into `%APPDATA%\OpenSound\bin\` while streaming progress via Tauri `Channel`.
pub async fn install_missing_binaries(
    on_progress: &Channel<BinaryProgressEvent>,
) -> AppResult<BinaryStatus> {
    let status = check_binaries()?;
    let bin_dir = storage::bin_dir()?;
    let client = http_client()?;

    if !status.yt_dlp_installed {
        let dest = bin_dir.join("yt-dlp.exe");
        send_bin_progress(
            on_progress,
            "yt-dlp",
            "downloading",
            0.0,
            "Baixando yt-dlp.exe oficial...",
        );
        download_file_with_progress(&client, YT_DLP_URL, &dest, |pct| {
            send_bin_progress(
                on_progress,
                "yt-dlp",
                "downloading",
                pct,
                &format!("Baixando yt-dlp.exe ({pct:.0}%)..."),
            );
        })
        .await?;
        send_bin_progress(on_progress, "yt-dlp", "done", 100.0, "yt-dlp.exe instalado.");
    }

    if !status.ffmpeg_installed {
        let zip_path = bin_dir.join("ffmpeg-download.tmp.zip");
        send_bin_progress(
            on_progress,
            "ffmpeg",
            "downloading",
            0.0,
            "Baixando FFmpeg oficial para Windows...",
        );

        let mut last_err = String::new();
        let mut downloaded = false;
        for url in FFMPEG_URLS {
            match download_file_with_progress(&client, url, &zip_path, |pct| {
                send_bin_progress(
                    on_progress,
                    "ffmpeg",
                    "downloading",
                    pct * 0.85,
                    &format!("Baixando FFmpeg ({pct:.0}%)..."),
                );
            })
            .await
            {
                Ok(()) => {
                    downloaded = true;
                    break;
                }
                Err(err) => {
                    last_err = err.to_string();
                }
            }
        }

        if !downloaded {
            let _ = fs::remove_file(&zip_path);
            return Err(AppError::Download(format!(
                "Falha ao baixar FFmpeg: {last_err}"
            )));
        }

        send_bin_progress(
            on_progress,
            "ffmpeg",
            "extracting",
            90.0,
            "Extraindo ffmpeg.exe...",
        );

        let zip_for_extract = zip_path.clone();
        let bin_dir_for_extract = bin_dir.clone();
        let extract_result = tokio::task::spawn_blocking(move || {
            extract_ffmpeg_from_zip(&zip_for_extract, &bin_dir_for_extract)
        })
        .await
        .map_err(|e| AppError::Download(format!("Falha na extração do FFmpeg: {e}")))?;

        let _ = fs::remove_file(&zip_path);
        extract_result?;

        send_bin_progress(on_progress, "ffmpeg", "done", 100.0, "ffmpeg.exe instalado.");
    }

    check_binaries()
}

async fn download_file_with_progress<F>(
    client: &Client,
    url: &str,
    dest: &Path,
    mut on_progress: F,
) -> AppResult<()>
where
    F: FnMut(f32),
{
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Download(format!("Erro de rede ao baixar '{url}': {e}")))?;

    if !response.status().is_success() {
        return Err(AppError::Download(format!(
            "Servidor retornou status {} ao baixar '{url}'.",
            response.status()
        )));
    }

    let total_size = response.content_length().unwrap_or(0);
    let tmp_dest = dest.with_extension("part");
    let mut file = File::create(&tmp_dest).map_err(|e| {
        AppError::io(
            format!("Falha ao criar arquivo temporário '{}'", tmp_dest.display()),
            e,
        )
    })?;

    let mut downloaded: u64 = 0;
    let mut last_reported_pct: f32 = -5.0;
    let mut stream = response.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res
            .map_err(|e| AppError::Download(format!("Erro durante stream de download: {e}")))?;
        if let Err(e) = file.write_all(&chunk) {
            drop(file);
            let _ = fs::remove_file(&tmp_dest);
            return Err(AppError::io("Erro ao gravar arquivo baixado", e));
        }
        downloaded += chunk.len() as u64;

        if total_size > 0 {
            let pct = ((downloaded as f64 / total_size as f64) * 100.0).min(100.0) as f32;
            if pct - last_reported_pct >= 1.5 || pct >= 100.0 {
                last_reported_pct = pct;
                on_progress(pct);
            }
        }
    }

    file.flush()
        .map_err(|e| AppError::io("Falha ao finalizar gravação de arquivo", e))?;
    drop(file);

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp_dest, dest).map_err(|e| {
        let _ = fs::remove_file(&tmp_dest);
        AppError::io(format!("Falha ao salvar arquivo em '{}'", dest.display()), e)
    })?;
    Ok(())
}

fn extract_ffmpeg_from_zip(zip_path: &Path, bin_dir: &Path) -> AppResult<()> {
    let file = File::open(zip_path)
        .map_err(|e| AppError::io("Falha ao abrir pacote zip do FFmpeg", e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| AppError::Download(format!("Arquivo zip do FFmpeg inválido: {e}")))?;

    let mut found_ffmpeg = false;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| AppError::Download(format!("Erro ao ler entrada do zip: {e}")))?;
        let name = entry.name().replace('\\', "/");

        if name.ends_with("/ffmpeg.exe") || name.eq_ignore_ascii_case("ffmpeg.exe") {
            let tmp_out = bin_dir.join("ffmpeg.exe.part");
            let out_path = bin_dir.join("ffmpeg.exe");
            {
                let mut out_file = File::create(&tmp_out)
                    .map_err(|e| AppError::io("Falha ao criar ffmpeg.exe", e))?;
                io::copy(&mut entry, &mut out_file)
                    .map_err(|e| AppError::io("Falha ao extrair ffmpeg.exe", e))?;
                out_file
                    .flush()
                    .map_err(|e| AppError::io("Falha ao finalizar ffmpeg.exe", e))?;
            }
            if out_path.exists() {
                let _ = fs::remove_file(&out_path);
            }
            fs::rename(&tmp_out, &out_path)
                .map_err(|e| AppError::io("Falha ao mover ffmpeg.exe extraído", e))?;
            found_ffmpeg = true;
            break;
        }
    }

    if !found_ffmpeg {
        return Err(AppError::Download(
            "Executável ffmpeg.exe não encontrado dentro do pacote baixado.".to_string(),
        ));
    }

    Ok(())
}

fn send_bin_progress(
    channel: &Channel<BinaryProgressEvent>,
    tool: &str,
    stage: &str,
    percent: f32,
    message: &str,
) {
    let _ = channel.send(BinaryProgressEvent {
        tool: tool.to_string(),
        stage: stage.to_string(),
        percent,
        message: message.to_string(),
    });
}

/// Runs `yt-dlp ytsearch10:"<query>" --dump-json --flat-playlist` and parses metadata.
pub async fn search_youtube(query: &str) -> AppResult<Vec<YouTubeSearchResult>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let status = check_binaries()?;
    let yt_dlp = status.yt_dlp_path.ok_or_else(|| {
        AppError::Download(
            "yt-dlp.exe não encontrado. Instale os binários primeiro em Configurações.".to_string(),
        )
    })?;

    let search_arg = format!("ytsearch10:{trimmed}");
    let mut cmd = Command::new(yt_dlp);
    cmd.args([
        &search_arg,
        "--dump-json",
        "--flat-playlist",
        "--no-warnings",
        "--encoding",
        "utf-8",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .await
        .map_err(|e| AppError::Download(format!("Falha ao executar yt-dlp: {e}")))?;

    if !output.status.success() && output.stdout.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::Download(format!(
            "yt-dlp retornou erro: {}",
            stderr.trim()
        )));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut results = Vec::new();

    for line in stdout.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(json) = serde_json::from_str::<Value>(line) else {
            continue;
        };

        let id = json
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if id.is_empty() {
            continue;
        }

        let title = json
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("Sem título")
            .to_string();
        let channel = json
            .get("channel")
            .or_else(|| json.get("uploader"))
            .and_then(|v| v.as_str())
            .unwrap_or("YouTube")
            .to_string();
        let duration_seconds = json.get("duration").and_then(|v| v.as_f64());
        let duration_text = json
            .get("duration_string")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| format_duration_opt(duration_seconds));

        let thumbnail = json
            .get("thumbnails")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.last())
            .and_then(|t| t.get("url"))
            .and_then(|u| u.as_str())
            .map(ToString::to_string)
            .or_else(|| {
                json.get("thumbnail")
                    .and_then(|u| u.as_str())
                    .map(ToString::to_string)
            })
            .or_else(|| Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")));

        let url = json
            .get("url")
            .and_then(|v| v.as_str())
            .filter(|u| u.starts_with("http"))
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("https://www.youtube.com/watch?v={id}"));

        results.push(YouTubeSearchResult {
            id,
            title,
            channel,
            duration_seconds,
            duration_text,
            thumbnail,
            url,
        });
    }

    Ok(results)
}

/// Downloads audio from YouTube as `.mp3` into `/efeitos` or `/sons` with optional trim
/// (`--download-sections "*MM:SS-MM:SS"`) and live progress streamed via Tauri `Channel`.
pub async fn download_youtube_audio(
    library_dir: &Path,
    request: YouTubeDownloadRequest,
    on_progress: &Channel<DownloadProgressEvent>,
) -> AppResult<String> {
    let status = check_binaries()?;
    let yt_dlp = status.yt_dlp_path.ok_or_else(|| {
        AppError::Download("yt-dlp.exe não encontrado. Instale os binários primeiro.".to_string())
    })?;
    let ffmpeg = status.ffmpeg_path.ok_or_else(|| {
        AppError::Download("ffmpeg.exe não encontrado. Instale os binários primeiro.".to_string())
    })?;

    storage::ensure_library_subfolders(library_dir)?;
    let target_dir = library_dir.join(request.category.folder_name());

    let sanitized_stem = storage::sanitize_filename_stem(&request.file_name);
    let unique_mp3_path =
        storage::resolve_unique_file_path(&target_dir, &format!("{sanitized_stem}.mp3"));
    let final_stem = unique_mp3_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&sanitized_stem)
        .to_string();

    // Download into an isolated pure-ASCII staging directory inside `%TEMP%` so `yt-dlp` and
    // `ffmpeg` never choke on non-ASCII characters (`°`, accents), `%` format specifiers, or
    // Windows codepage issues (`[Errno 22] Invalid argument`). Move the final `.mp3` atomically.
    let staging_dir = env::temp_dir().join(format!("opensound_yt_{}", Uuid::new_v4()));
    fs::create_dir_all(&staging_dir)
        .map_err(|e| AppError::io("Falha ao criar pasta temporária de download", e))?;
    let temp_stem = "opensound_audio";
    let output_template = staging_dir
        .join(format!("{temp_stem}.%(ext)s"))
        .to_string_lossy()
        .to_string();

    let ffmpeg_dir = Path::new(&ffmpeg)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| ffmpeg.clone());

    let mut args: Vec<String> = vec![
        "-x".to_string(),
        "--audio-format".to_string(),
        "mp3".to_string(),
        "--audio-quality".to_string(),
        "0".to_string(),
        "--no-playlist".to_string(),
        "--newline".to_string(),
        "--progress".to_string(),
        "--encoding".to_string(),
        "utf-8".to_string(),
        "--windows-filenames".to_string(),
        "--ffmpeg-location".to_string(),
        ffmpeg_dir,
        "-o".to_string(),
        output_template,
    ];

    if let Some(js_runtime) = detect_js_runtime() {
        args.push("--js-runtimes".to_string());
        args.push(js_runtime);
    }

    let start = request
        .start_time
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let end = request
        .end_time
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if start.is_some() || end.is_some() {
        let start_val = start.unwrap_or("00:00");
        let end_val = end.unwrap_or("inf");
        if let Err(err) = validate_trim_timestamp(start_val) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
        if end_val != "inf" {
            if let Err(err) = validate_trim_timestamp(end_val) {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(err);
            }
        }
        args.push("--download-sections".to_string());
        args.push(format!("*{start_val}-{end_val}"));
        args.push("--force-keyframes-at-cuts".to_string());
    }

    args.push(request.url.clone());

    send_download_progress(
        on_progress,
        "youtube",
        5.0,
        "Iniciando extração via yt-dlp...",
        false,
        None,
    );

    let mut cmd = Command::new(yt_dlp);
    cmd.args(&args)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|e| {
        let _ = fs::remove_dir_all(&staging_dir);
        AppError::Download(format!("Falha ao iniciar yt-dlp: {e}"))
    })?;

    let stdout = child.stdout.take().ok_or_else(|| {
        let _ = fs::remove_dir_all(&staging_dir);
        AppError::Download("Não foi possível capturar saída do yt-dlp.".to_string())
    })?;
    let stderr = child.stderr.take().ok_or_else(|| {
        let _ = fs::remove_dir_all(&staging_dir);
        AppError::Download("Não foi possível capturar erros do yt-dlp.".to_string())
    })?;

    let channel_for_out = on_progress.clone();
    let stdout_task = tokio::spawn(async move {
        let mut reader = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            if let Some(pct) = parse_ytdlp_percent(&line) {
                send_download_progress(
                    &channel_for_out,
                    "youtube",
                    (pct * 0.85).clamp(5.0, 88.0),
                    &format!("Baixando fluxo de áudio ({pct:.1}%)..."),
                    false,
                    None,
                );
            } else if line.contains("[ExtractAudio]") || line.contains("Destination:") {
                send_download_progress(
                    &channel_for_out,
                    "youtube",
                    92.0,
                    "Transcodificando para MP3 via FFmpeg...",
                    false,
                    None,
                );
            }
        }
    });

    let stderr_task = tokio::spawn(async move {
        let mut reader = BufReader::new(stderr).lines();
        let mut errors = Vec::new();
        while let Ok(Some(line)) = reader.next_line().await {
            if !line.trim().is_empty() {
                errors.push(line);
            }
        }
        errors
    });

    let exit = child.wait().await.map_err(|e| {
        let _ = fs::remove_dir_all(&staging_dir);
        AppError::Download(format!("Erro aguardando término do yt-dlp: {e}"))
    })?;

    let _ = stdout_task.await;
    let stderr_lines = stderr_task.await.unwrap_or_default();

    if !exit.success() {
        let _ = fs::remove_dir_all(&staging_dir);
        let err_msg = stderr_lines
            .into_iter()
            .rev()
            .find(|l| l.contains("ERROR:"))
            .unwrap_or_else(|| "Falha ao baixar áudio do YouTube.".to_string());
        send_download_progress(
            on_progress,
            "youtube",
            0.0,
            &err_msg,
            true,
            Some(err_msg.clone()),
        );
        return Err(AppError::Download(err_msg));
    }

    let staged_mp3 = staging_dir.join(format!("{temp_stem}.mp3"));
    if !staged_mp3.is_file() {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(AppError::Download(
            "O yt-dlp concluiu, mas o arquivo MP3 convertido não foi encontrado.".to_string(),
        ));
    }

    // Move across drives safely (rename first, fallback to copy + remove)
    if fs::rename(&staged_mp3, &unique_mp3_path).is_err() {
        if let Err(err) = fs::copy(&staged_mp3, &unique_mp3_path) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(AppError::io(
                format!(
                    "Falha ao mover MP3 para '{}'",
                    unique_mp3_path.display()
                ),
                err,
            ));
        }
    }
    let _ = fs::remove_dir_all(&staging_dir);

    send_download_progress(
        on_progress,
        "youtube",
        100.0,
        "Áudio salvo na biblioteca.",
        true,
        None,
    );

    Ok(storage::build_relative_path(
        request.category,
        &format!("{final_stem}.mp3"),
    ))
}

/// Detects an available JS runtime (`deno`, `node`, or `bun`) on `PATH` so `yt-dlp` can solve
/// YouTube player signature challenges without hitting HTTP 403.
fn detect_js_runtime() -> Option<String> {
    let candidates = [
        ("deno", "deno.exe"),
        ("node", "node.exe"),
        ("bun", "bun.exe"),
    ];
    let path_var = env::var_os("PATH")?;
    for (runtime_name, exe_name) in candidates {
        for dir in env::split_paths(&path_var) {
            if dir.join(exe_name).is_file() {
                return Some(runtime_name.to_string());
            }
        }
    }
    None
}

pub fn validate_trim_timestamp(ts: &str) -> AppResult<()> {
    let parts: Vec<&str> = ts.split(':').collect();
    let valid = !parts.is_empty()
        && parts.len() <= 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit() || c == '.'));
    if !valid {
        return Err(AppError::Validation(format!(
            "Formato de tempo inválido '{ts}'. Use MM:SS ou HH:MM:SS."
        )));
    }
    Ok(())
}

pub fn parse_ytdlp_percent(line: &str) -> Option<f32> {
    if !line.contains("[download]") || !line.contains('%') {
        return None;
    }
    for token in line.split_whitespace() {
        if let Some(num_str) = token.strip_suffix('%') {
            if let Ok(val) = num_str.parse::<f32>() {
                return Some(val.clamp(0.0, 100.0));
            }
        }
    }
    None
}

/// Scrapes `https://www.myinstants.com/pt/search/?name=<query>` using `reqwest` + `scraper`.
pub async fn search_myinstants(query: &str) -> AppResult<Vec<MyInstantsResult>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let client = http_client()?;
    let encoded = urlencoding::encode(trimmed);
    let url = format!("https://www.myinstants.com/pt/search/?name={encoded}");

    let response = client
        .get(&url)
        .header("Accept-Language", "pt-BR,pt;q=0.9,en;q=0.8")
        .send()
        .await
        .map_err(|e| AppError::Download(format!("Falha ao consultar MyInstants: {e}")))?;

    if !response.status().is_success() {
        return Err(AppError::Download(format!(
            "MyInstants respondeu com status HTTP {}.",
            response.status()
        )));
    }

    let html_body = response
        .text()
        .await
        .map_err(|e| AppError::Download(format!("Falha ao ler resposta do MyInstants: {e}")))?;

    parse_myinstants_html(&html_body)
}

/// Parses MyInstants search results HTML into structured `MyInstantsResult` items.
pub fn parse_myinstants_html(html: &str) -> AppResult<Vec<MyInstantsResult>> {
    let document = Html::parse_document(html);
    let card_sel = Selector::parse("div.instant")
        .map_err(|_| AppError::Download("Seletor interno inválido (div.instant).".to_string()))?;
    let button_sel = Selector::parse("button.small-button").map_err(|_| {
        AppError::Download("Seletor interno inválido (button.small-button).".to_string())
    })?;
    let link_sel = Selector::parse("a.instant-link").map_err(|_| {
        AppError::Download("Seletor interno inválido (a.instant-link).".to_string())
    })?;
    let color_sel = Selector::parse("div.small-button-background").map_err(|_| {
        AppError::Download("Seletor interno inválido (div.small-button-background).".to_string())
    })?;

    let mut results = Vec::new();

    for card in document.select(&card_sel) {
        let Some(button) = card.select(&button_sel).next() else {
            continue;
        };
        let Some(onclick) = button.value().attr("onclick") else {
            continue;
        };
        let Some(raw_mp3_path) = extract_mp3_from_onclick(onclick) else {
            continue;
        };

        let mp3_url = if raw_mp3_path.starts_with("http://") || raw_mp3_path.starts_with("https://")
        {
            raw_mp3_path
        } else if raw_mp3_path.starts_with('/') {
            format!("https://www.myinstants.com{raw_mp3_path}")
        } else {
            format!("https://www.myinstants.com/{raw_mp3_path}")
        };

        let title = card
            .select(&link_sel)
            .next()
            .map(|a| a.text().collect::<Vec<_>>().join(" ").trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| button.value().attr("title").map(|s| s.trim().to_string()))
            .unwrap_or_else(|| "Som MyInstants".to_string());

        let color = card
            .select(&color_sel)
            .next()
            .and_then(|el| el.value().attr("style"))
            .and_then(extract_css_color)
            .unwrap_or_else(|| "#F59E0B".to_string());

        results.push(MyInstantsResult {
            title,
            color,
            mp3_url,
        });
    }

    Ok(results)
}

fn extract_mp3_from_onclick(onclick: &str) -> Option<String> {
    for quote in ['\'', '"'] {
        let mut rest = onclick;
        while let Some(start) = rest.find(quote) {
            let after_start = &rest[start + 1..];
            if let Some(end) = after_start.find(quote) {
                let candidate = &after_start[..end];
                if candidate.contains(".mp3") || candidate.starts_with("/media/sounds/") {
                    return Some(candidate.to_string());
                }
                rest = &after_start[end + 1..];
            } else {
                break;
            }
        }
    }
    None
}

fn extract_css_color(style: &str) -> Option<String> {
    for decl in style.split(';') {
        let mut parts = decl.splitn(2, ':');
        let prop = parts.next()?.trim().to_ascii_lowercase();
        let val = parts.next()?.trim();
        if prop == "background-color" || prop == "background" {
            if let Some(hex_start) = val.find('#') {
                let hex: String = val[hex_start..]
                    .chars()
                    .take_while(|c| *c == '#' || c.is_ascii_hexdigit())
                    .collect();
                if hex.len() == 4 || hex.len() == 7 {
                    return Some(hex);
                }
            }
        }
    }
    None
}

/// Fetches a remote audio URL into RAM (streaming via `reqwest`) for zero-disk preview.
pub async fn fetch_remote_audio_bytes(url: &str) -> AppResult<Vec<u8>> {
    let client = http_client()?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::Download(format!("Erro ao baixar preview remoto: {e}")))?;

    if !response.status().is_success() {
        return Err(AppError::Download(format!(
            "Não foi possível carregar preview remoto (HTTP {}).",
            response.status()
        )));
    }

    let mut buffer = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk
            .map_err(|e| AppError::Download(format!("Erro durante stream de preview: {e}")))?;
        buffer.extend_from_slice(&bytes);
        if buffer.len() > MAX_PREVIEW_BYTES {
            return Err(AppError::Download(
                "Arquivo remoto excede o limite de preview (25 MB).".to_string(),
            ));
        }
    }
    Ok(buffer)
}

/// Downloads a MyInstants `.mp3` directly into `<library_dir>/{efeitos|sons}` with `Channel` progress.
pub async fn download_myinstants_sound(
    library_dir: &Path,
    title: &str,
    mp3_url: &str,
    category: AudioCategory,
    on_progress: &Channel<DownloadProgressEvent>,
) -> AppResult<String> {
    storage::ensure_library_subfolders(library_dir)?;
    let target_dir = library_dir.join(category.folder_name());

    let stem = storage::sanitize_filename_stem(title);
    let dest_path = storage::resolve_unique_file_path(&target_dir, &format!("{stem}.mp3"));
    let client = http_client()?;

    send_download_progress(
        on_progress,
        "myinstants",
        10.0,
        &format!("Baixando '{title}'..."),
        false,
        None,
    );

    download_file_with_progress(&client, mp3_url, &dest_path, |pct| {
        send_download_progress(
            on_progress,
            "myinstants",
            pct,
            &format!("Baixando '{title}' ({pct:.0}%)..."),
            false,
            None,
        );
    })
    .await?;

    send_download_progress(
        on_progress,
        "myinstants",
        100.0,
        "Som salvo na biblioteca.",
        true,
        None,
    );

    let file_name = dest_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sound.mp3");
    Ok(storage::build_relative_path(category, file_name))
}

/// Copies user-selected local audio files (`.mp3`, `.wav`, `.ogg`, `.flac`) into `/efeitos` or `/sons`.
pub fn import_local_audio_files(
    library_dir: &Path,
    source_paths: Vec<String>,
    category: AudioCategory,
) -> AppResult<usize> {
    storage::ensure_library_subfolders(library_dir)?;
    let target_dir = library_dir.join(category.folder_name());
    let mut imported = 0usize;

    for raw_path in source_paths {
        let src = PathBuf::from(&raw_path);
        if !src.is_file() || !storage::is_supported_audio_file(&src) {
            continue;
        }
        let Some(file_name) = src.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let dst = storage::resolve_unique_file_path(&target_dir, file_name);
        fs::copy(&src, &dst).map_err(|e| {
            AppError::io(
                format!(
                    "Falha ao importar '{}' para '{}'",
                    src.display(),
                    dst.display()
                ),
                e,
            )
        })?;
        imported += 1;
    }

    Ok(imported)
}

fn send_download_progress(
    channel: &Channel<DownloadProgressEvent>,
    source: &str,
    percent: f32,
    status: &str,
    done: bool,
    error: Option<String>,
) {
    let _ = channel.send(DownloadProgressEvent {
        source: source.to_string(),
        percent,
        status: status.to_string(),
        done,
        error,
    });
}

fn format_duration_opt(secs: Option<f64>) -> String {
    let Some(total) = secs else {
        return "--:--".to_string();
    };
    let s = total.round() as u64;
    let hours = s / 3600;
    let mins = (s % 3600) / 60;
    let rem = s % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{rem:02}")
    } else {
        format!("{mins:02}:{rem:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_myinstants_html_extracts_title_color_and_absolute_url() {
        let fixture = r#"
        <html><body>
          <div class="instant">
            <div class="small-button-background" style="background-color:#EF4444;"></div>
            <button class="small-button" onclick="play('/media/sounds/vine-boom.mp3', 'loader-1', 'vine-boom')" title="Vine Boom"></button>
            <a class="instant-link" href="/instant/vine-boom/">Vine Boom</a>
          </div>
          <div class="instant">
            <div class="small-button-background" style="background: #22C55E"></div>
            <button class="small-button" onclick='play("https://cdn.example.com/airhorn.mp3")' title="Fallback"></button>
            <a class="instant-link" href="/instant/airhorn/">Airhorn MLG</a>
          </div>
        </body></html>
        "#;

        let parsed = parse_myinstants_html(fixture).expect("fixture parses");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].title, "Vine Boom");
        assert_eq!(parsed[0].color, "#EF4444");
        assert_eq!(
            parsed[0].mp3_url,
            "https://www.myinstants.com/media/sounds/vine-boom.mp3"
        );
        assert_eq!(parsed[1].title, "Airhorn MLG");
        assert_eq!(parsed[1].color, "#22C55E");
        assert_eq!(parsed[1].mp3_url, "https://cdn.example.com/airhorn.mp3");
    }

    #[test]
    fn validate_trim_timestamp_accepts_mm_ss_and_rejects_garbage() {
        assert!(validate_trim_timestamp("00:15").is_ok());
        assert!(validate_trim_timestamp("01:02:30.5").is_ok());
        assert!(validate_trim_timestamp("15").is_ok());
        assert!(validate_trim_timestamp("00:15;rm -rf").is_err());
        assert!(validate_trim_timestamp("1:2:3:4").is_err());
        assert!(validate_trim_timestamp("").is_err());
    }

    #[test]
    fn parse_ytdlp_percent_extracts_clamped_value() {
        assert_eq!(
            parse_ytdlp_percent("[download]  42.8% of 3.20MiB at 1.2MiB/s"),
            Some(42.8)
        );
        assert_eq!(parse_ytdlp_percent("[ExtractAudio] Destination: a.mp3"), None);
    }
}
