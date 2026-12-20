//! Local AI hardware profiling, model recommendations, Ollama chat, and Whisper voice-to-notes.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static CANCEL_DOWNLOAD: AtomicBool = AtomicBool::new(false);

pub fn cancel_download() {
    CANCEL_DOWNLOAD.store(true, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HardwareTier {
    Compact,  // < 12 GB RAM
    Standard, // 12 - 23 GB RAM
    Pro,      // 24+ GB RAM
}

impl HardwareTier {
    pub fn label(self) -> &'static str {
        match self {
            HardwareTier::Compact => "Compact (8 GB class)",
            HardwareTier::Standard => "Standard (16 GB class)",
            HardwareTier::Pro => "Pro (24 GB+ class)",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DeviceSpecs {
    pub chip: String,
    pub cores: usize,
    pub ram_gb: u64,
    pub free_disk_gb: u64,
    pub tier: HardwareTier,
}

impl DeviceSpecs {
    pub fn detect() -> Self {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let chip = detect_chip();
        let ram_gb = detect_ram_gb();
        let free_disk_gb = detect_free_disk_gb();
        let tier = if ram_gb >= 24 {
            HardwareTier::Pro
        } else if ram_gb >= 12 {
            HardwareTier::Standard
        } else {
            HardwareTier::Compact
        };
        Self { chip, cores, ram_gb, free_disk_gb, tier }
    }

    pub fn recommended_chat_model(&self) -> &'static str {
        match self.tier {
            HardwareTier::Compact => "llama3.2:3b",
            HardwareTier::Standard => "qwen2.5:7b",
            HardwareTier::Pro => "qwen2.5:14b",
        }
    }

    pub fn recommended_voice_model(&self) -> &'static str {
        match self.tier {
            HardwareTier::Compact => "base",
            HardwareTier::Standard => "small",
            HardwareTier::Pro => "large-v3-turbo-q5_0",
        }
    }
}

pub const CHAT_MODELS: [(&str, &str, &str); 4] = [
    ("llama3.2:3b", "Llama 3.2 3B", "~2.0 GB · Fast on 8 GB+ RAM"),
    ("qwen2.5:7b", "Qwen 2.5 7B", "~4.7 GB · Best balance for 16 GB RAM"),
    ("llama3.1:8b", "Llama 3.1 8B", "~4.9 GB · Strong general Q&A"),
    ("qwen2.5:14b", "Qwen 2.5 14B", "~9.0 GB · Deep reasoning (24 GB+ RAM)"),
];

pub const VOICE_MODELS: [(&str, &str, &str); 4] = [
    ("base", "Whisper Base", "~142 MB · Ultra-fast offline dictation"),
    ("small", "Whisper Small", "~466 MB · Great accuracy & speed"),
    ("medium-q5_0", "Whisper Medium Q5", "~539 MB · High accuracy"),
    ("large-v3-turbo-q5_0", "Whisper Large v3 Turbo", "~574 MB · Best multilingual accuracy"),
];

fn detect_chip() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("sysctl").args(["-n", "machdep.cpu.brand_string"]).output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(raw) = std::fs::read_to_string("/proc/cpuinfo") {
            for line in raw.lines() {
                if let Some(rest) = line.strip_prefix("model name")
                    && let Some((_, val)) = rest.split_once(':')
                {
                    let s = val.trim().to_string();
                    if !s.is_empty() {
                        return s;
                    }
                }
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(out) = Command::new("powershell")
            .args(["-NoProfile", "-Command", "(Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name)"])
            .output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    format!("{} CPU", std::env::consts::ARCH)
}

fn detect_ram_gb() -> u64 {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("sysctl").args(["-n", "hw.memsize"]).output()
            && out.status.success()
            && let Ok(bytes) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>()
        {
            return (bytes / (1024 * 1024 * 1024)).max(1);
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(raw) = std::fs::read_to_string("/proc/meminfo") {
            for line in raw.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    let kb: u64 = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                    if kb > 0 {
                        return ((kb + 524_288) / 1_048_576).max(1);
                    }
                }
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(out) = Command::new("powershell")
            .args(["-NoProfile", "-Command", "[math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)"])
            .output()
            && out.status.success()
            && let Ok(gb) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>()
        {
            return gb.max(1);
        }
    }
    8
}

fn detect_free_disk_gb() -> u64 {
    let dir = crate::store::Store::settings_dir();
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(not(windows))]
    {
        if let Ok(out) = Command::new("df").args(["-k", &dir.to_string_lossy()]).output()
            && out.status.success()
        {
            let txt = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = txt.lines().nth(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if let Some(avail_kb) = cols.get(3).and_then(|s| s.parse::<u64>().ok()) {
                    return avail_kb / (1024 * 1024);
                }
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(out) = Command::new("powershell")
            .args(["-NoProfile", "-Command", "[math]::Floor((Get-PSDrive -Name ($env:USERPROFILE.Substring(0,1))).Free / 1GB)"])
            .output()
            && out.status.success()
            && let Ok(gb) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>()
        {
            return gb;
        }
    }
    0
}

fn find_bin(names: &[&str], extra_paths: &[&str]) -> Option<PathBuf> {
    if let Some(path_os) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_os) {
            for name in names {
                let cand = dir.join(name);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    for p in extra_paths {
        let cand = PathBuf::from(p);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

pub fn find_ollama() -> Option<PathBuf> {
    find_bin(
        &[if cfg!(windows) { "ollama.exe" } else { "ollama" }],
        &[
            "/opt/homebrew/bin/ollama",
            "/usr/local/bin/ollama",
            "/Applications/Ollama.app/Contents/Resources/ollama",
            "/usr/bin/ollama",
        ],
    )
}

pub fn find_whisper_cli() -> Option<PathBuf> {
    find_bin(
        &[
            if cfg!(windows) { "whisper-cli.exe" } else { "whisper-cli" },
            if cfg!(windows) { "whisper-cpp.exe" } else { "whisper-cpp" },
        ],
        &[
            "/opt/homebrew/bin/whisper-cli",
            "/usr/local/bin/whisper-cli",
            "/opt/homebrew/bin/whisper-cpp",
            "/usr/local/bin/whisper-cpp",
        ],
    )
}

pub fn find_brew() -> Option<PathBuf> {
    find_bin(&["brew"], &["/opt/homebrew/bin/brew", "/usr/local/bin/brew"])
}

fn ollama_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .http_status_as_error(false)
        .build()
        .into()
}

pub fn ollama_installed_models() -> Option<Vec<String>> {
    let agent = ollama_agent(2);
    let mut resp = agent.get("http://127.0.0.1:11434/api/tags").call().ok()?;
    if resp.status().as_u16() != 200 {
        return None;
    }
    let text = resp.body_mut().read_to_string().ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    let models = json
        .get("models")?
        .as_array()?
        .iter()
        .filter_map(|m| m.get("name")?.as_str().map(str::to_string))
        .collect();
    Some(models)
}

pub fn start_ollama() -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    if Path::new("/Applications/Ollama.app").exists() {
        let _ = Command::new("open").args(["-g", "-a", "Ollama"]).status();
        for _ in 0..16 {
            std::thread::sleep(Duration::from_millis(250));
            if ollama_installed_models().is_some() {
                return Ok(());
            }
        }
    }
    let bin = find_ollama().ok_or_else(|| anyhow::anyhow!("Ollama is not installed"))?;
    Command::new(bin)
        .arg("serve")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(250));
        if ollama_installed_models().is_some() {
            return Ok(());
        }
    }
    anyhow::bail!("Ollama started, but did not respond on port 11434 yet")
}

pub fn pull_ollama_model(model: &str, mut on_progress: impl FnMut(u8, &str)) -> anyhow::Result<()> {
    CANCEL_DOWNLOAD.store(false, Ordering::Relaxed);
    if ollama_installed_models().is_none() {
        start_ollama()?;
    }
    let agent = ollama_agent(1800);
    let payload = serde_json::json!({ "name": model, "stream": true }).to_string();
    let mut resp = agent
        .post("http://127.0.0.1:11434/api/pull")
        .header("Content-Type", "application/json")
        .send(payload.as_bytes())?;
    if resp.status().as_u16() >= 400 {
        let msg = resp.body_mut().read_to_string().unwrap_or_default();
        anyhow::bail!("Ollama pull failed: {msg}");
    }
    let reader = BufReader::new(resp.body_mut().as_reader());
    for line in reader.lines().map_while(Result::ok) {
        if CANCEL_DOWNLOAD.load(Ordering::Relaxed) {
            anyhow::bail!("Download cancelled");
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
            if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
                anyhow::bail!("{err}");
            }
            let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("Downloading");
            let total = v.get("total").and_then(|n| n.as_u64()).unwrap_or(0);
            let done = v.get("completed").and_then(|n| n.as_u64()).unwrap_or(0);
            let pct = if total > 0 { ((done * 100) / total).min(100) as u8 } else { 0 };
            on_progress(pct, status);
        }
    }
    Ok(())
}

pub fn ollama_chat(model: &str, system: &str, prompt: &str) -> anyhow::Result<String> {
    if ollama_installed_models().is_none() {
        start_ollama()?;
    }
    let agent = ollama_agent(120);
    let payload = serde_json::json!({
        "model": model,
        "stream": false,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": prompt }
        ]
    })
    .to_string();
    let mut resp = agent
        .post("http://127.0.0.1:11434/api/chat")
        .header("Content-Type", "application/json")
        .send(payload.as_bytes())?;
    let text = resp.body_mut().read_to_string()?;
    let json: serde_json::Value = serde_json::from_str(&text)?;
    if let Some(err) = json.get("error").and_then(|e| e.as_str()) {
        anyhow::bail!("{err}");
    }
    json.get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("Empty response from Ollama"))
}

#[derive(Clone, Copy, Debug)]
pub struct ApiProviderInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub default_model: &'static str,
    pub default_base_url: &'static str,
}

pub const API_PROVIDERS: &[ApiProviderInfo] = &[
    ApiProviderInfo {
        id: "openai",
        label: "OpenAI",
        default_model: "gpt-4o-mini",
        default_base_url: "https://api.openai.com/v1/chat/completions",
    },
    ApiProviderInfo {
        id: "anthropic",
        label: "Anthropic",
        default_model: "claude-3-5-sonnet-latest",
        default_base_url: "https://api.anthropic.com/v1/messages",
    },
    ApiProviderInfo {
        id: "gemini",
        label: "Google Gemini",
        default_model: "gemini-2.5-flash",
        default_base_url: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
    },
    ApiProviderInfo {
        id: "groq",
        label: "Groq",
        default_model: "llama-3.3-70b-versatile",
        default_base_url: "https://api.groq.com/openai/v1/chat/completions",
    },
    ApiProviderInfo {
        id: "openrouter",
        label: "OpenRouter",
        default_model: "openai/gpt-4o-mini",
        default_base_url: "https://openrouter.ai/api/v1/chat/completions",
    },
    ApiProviderInfo {
        id: "custom",
        label: "Custom",
        default_model: "gpt-4o-mini",
        default_base_url: "https://api.openai.com/v1/chat/completions",
    },
];

pub fn api_provider_info(id: &str) -> Option<&'static ApiProviderInfo> {
    API_PROVIDERS.iter().find(|p| p.id == id)
}

pub fn cloud_chat(
    provider: &str,
    api_key: &str,
    model: &str,
    base_url: &str,
    system: &str,
    prompt: &str,
) -> anyhow::Result<String> {
    let key = api_key.trim();
    if key.is_empty() {
        anyhow::bail!("No API key configured for {provider}. Add your API key in Settings › AI Capabilities.");
    }
    let info = api_provider_info(provider);
    let model = if model.trim().is_empty() {
        info.map(|i| i.default_model).unwrap_or("gpt-4o-mini")
    } else {
        model.trim()
    };
    let endpoint = if provider == "custom" && !base_url.trim().is_empty() {
        base_url.trim()
    } else {
        info.map(|i| i.default_base_url).unwrap_or("https://api.openai.com/v1/chat/completions")
    };

    let agent = ollama_agent(120);
    if provider == "anthropic" {
        let payload = serde_json::json!({
            "model": model,
            "max_tokens": 2048,
            "system": system,
            "messages": [
                { "role": "user", "content": prompt }
            ]
        })
        .to_string();
        let mut resp = agent
            .post(endpoint)
            .header("Content-Type", "application/json")
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .send(payload.as_bytes())?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string()?;
        let json: serde_json::Value = serde_json::from_str(&text)
            .map_err(|_| anyhow::anyhow!("Anthropic error (HTTP {status}): {text}"))?;
        if let Some(err) = json.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()) {
            anyhow::bail!("{err}");
        }
        return json
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.iter().find_map(|b| b.get("text").and_then(|t| t.as_str())))
            .map(str::to_string)
            .ok_or_else(|| anyhow::anyhow!("Empty response from Anthropic (HTTP {status})"));
    }

    let payload = serde_json::json!({
        "model": model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": prompt }
        ]
    })
    .to_string();
    let mut req = agent
        .post(endpoint)
        .header("Content-Type", "application/json")
        .header("Authorization", &format!("Bearer {key}"));
    if provider == "openrouter" {
        req = req.header("HTTP-Referer", "https://github.com/iad1tya/Kiku").header("X-Title", "Kiku");
    }
    let mut resp = req.send(payload.as_bytes())?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string()?;
    let json: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| anyhow::anyhow!("API error (HTTP {status}): {text}"))?;
    if let Some(err) = json.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()) {
        anyhow::bail!("{err}");
    }
    json.get("choices")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("Empty response from {provider} (HTTP {status})"))
}

pub fn models_dir() -> PathBuf {
    crate::store::Store::settings_dir().join("models")
}

pub fn whisper_model_path(name: &str) -> PathBuf {
    models_dir().join(format!("ggml-{name}.bin"))
}

pub fn download_whisper_model(name: &str, mut on_progress: impl FnMut(u8, u64, u64)) -> anyhow::Result<PathBuf> {
    CANCEL_DOWNLOAD.store(false, Ordering::Relaxed);
    let dst = whisper_model_path(name);
    if dst.is_file() {
        let len = dst.metadata().map(|m| m.len()).unwrap_or(0);
        on_progress(100, len, len);
        return Ok(dst);
    }
    if let Some(p) = dst.parent() {
        std::fs::create_dir_all(p)?;
    }
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{name}.bin");
    let tmp = dst.with_extension("bin.part");
    let _ = std::fs::remove_file(&tmp);

    // Query Content-Length quickly so we can show exact MB progress
    let total: u64 = Command::new("curl")
        .args(["-fsIL", "--max-time", "10", &url])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .rev()
                .find_map(|l| {
                    let lower = l.to_ascii_lowercase();
                    lower.strip_prefix("content-length:")?.trim().parse::<u64>().ok()
                })
        })
        .unwrap_or(0);

    // Prefer curl (HTTP/2 + fast TLS) and poll .part size for smooth progress
    if let Ok(mut child) = Command::new("curl")
        .args(["-fSL", "--http2", "--retry", "2", "-o"])
        .arg(&tmp)
        .arg(&url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        loop {
            if CANCEL_DOWNLOAD.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&tmp);
                anyhow::bail!("Download cancelled");
            }
            let got = tmp.metadata().map(|m| m.len()).unwrap_or(0);
            let pct = if total > 0 { ((got * 100) / total).min(99) as u8 } else { 0 };
            on_progress(pct, got, total);
            match child.try_wait()? {
                Some(status) => {
                    if status.success() {
                        std::fs::rename(&tmp, &dst)?;
                        let final_len = dst.metadata().map(|m| m.len()).unwrap_or(total);
                        on_progress(100, final_len, final_len);
                        return Ok(dst);
                    }
                    let mut err_s = String::new();
                    if let Some(mut se) = child.stderr.take() {
                        let _ = se.read_to_string(&mut err_s);
                    }
                    let _ = std::fs::remove_file(&tmp);
                    anyhow::bail!("{}", err_s.lines().last().unwrap_or("curl download failed"));
                }
                None => std::thread::sleep(Duration::from_millis(120)),
            }
        }
    }

    // Fallback to ureq
    let agent = ollama_agent(1800);
    let mut resp = agent.get(&url).call()?;
    if resp.status().as_u16() >= 400 {
        anyhow::bail!("Download failed (HTTP {})", resp.status().as_u16());
    }
    let u_total = resp
        .headers()
        .get("Content-Length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(total);
    let mut file = std::fs::File::create(&tmp)?;
    let mut reader = resp.body_mut().as_reader();
    let mut buf = vec![0u8; 262_144];
    let mut got = 0u64;
    let mut last_pct = 255u8;
    loop {
        if CANCEL_DOWNLOAD.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&tmp);
            anyhow::bail!("Download cancelled");
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        got += n as u64;
        if u_total > 0 {
            let pct = ((got * 100) / u_total).min(100) as u8;
            if pct != last_pct {
                last_pct = pct;
                on_progress(pct, got, u_total);
            }
        }
    }
    file.flush()?;
    std::fs::rename(&tmp, &dst)?;
    on_progress(100, got, u_total.max(got));
    Ok(dst)
}

pub fn install_whisper_brew(mut on_status: impl FnMut(&str)) -> anyhow::Result<()> {
    let brew = find_brew().ok_or_else(|| anyhow::anyhow!("Homebrew not found. Run: brew install whisper-cpp"))?;
    on_status("Starting Homebrew…");
    let mut child = Command::new(brew)
        .args(["install", "whisper-cpp"])
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(out) = child.stdout.take() {
        let reader = BufReader::new(out);
        for line in reader.lines().map_while(Result::ok) {
            let l = line.trim();
            if l.contains("Fetching") {
                on_status("Fetching whisper-cpp…");
            } else if l.contains("Downloading") {
                on_status("Downloading dependencies…");
            } else if l.contains("Pouring") {
                on_status("Pouring bottle…");
            } else if l.contains("Installing") {
                on_status("Installing whisper-cpp…");
            } else if !l.is_empty() && l.starts_with("==>") {
                on_status(l.trim_start_matches("==>").trim());
            }
        }
    }
    let status = child.wait()?;
    if !status.success() {
        let mut err_s = String::new();
        if let Some(mut se) = child.stderr.take() {
            let _ = se.read_to_string(&mut err_s);
        }
        anyhow::bail!("{}", err_s.lines().last().unwrap_or("brew install whisper-cpp failed"));
    }
    Ok(())
}

pub fn start_recording(wav_path: &Path) -> anyhow::Result<Child> {
    if let Some(p) = wav_path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut child = if let Some(rec) = find_bin(&["rec"], &["/opt/homebrew/bin/rec", "/usr/local/bin/rec"]) {
        Command::new(rec)
            .args(["-q", "-r", "16000", "-c", "1", "-b", "16"])
            .arg(wav_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?
    } else if let Some(ffmpeg) = find_bin(&["ffmpeg"], &["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"]) {
        #[cfg(target_os = "macos")]
        let args = ["-y", "-f", "avfoundation", "-i", ":0", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"];
        #[cfg(not(any(target_os = "macos", windows)))]
        let args = ["-y", "-f", "pulse", "-i", "default", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"];
        #[cfg(windows)]
        let args = ["-y", "-f", "dshow", "-i", "audio=Microphone", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"];
        Command::new(ffmpeg)
            .args(args)
            .arg(wav_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?
    } else {
        #[cfg(target_os = "macos")]
        if Path::new("/usr/bin/swift").exists() {
            let script = format!(
                "import AVFoundation, Foundation\n\
                 let url = URL(fileURLWithPath: {:?})\n\
                 let settings: [String: Any] = [AVFormatIDKey: Int(kAudioFormatLinearPCM), AVSampleRateKey: 16000, AVNumberOfChannelsKey: 1, AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false]\n\
                 let rec = try AVAudioRecorder(url: url, settings: settings)\n\
                 rec.record()\n\
                 signal(SIGINT, SIG_IGN)\n\
                 let src = DispatchSource.makeSignalSource(signal: SIGINT, queue: .main)\n\
                 src.setEventHandler {{ rec.stop(); exit(0) }}\n\
                 src.resume()\n\
                 dispatchMain()\n",
                wav_path.to_string_lossy()
            );
            Command::new("/usr/bin/swift")
                .args(["-e", &script])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()?
        } else {
            anyhow::bail!("No audio recorder found. Install sox (`brew install sox`) or ffmpeg (`brew install ffmpeg`).");
        }
        #[cfg(not(target_os = "macos"))]
        anyhow::bail!("No audio recorder found. Install sox or ffmpeg.");
    };

    // Verify recorder did not fail immediately (e.g. missing mic permission or device)
    std::thread::sleep(Duration::from_millis(250));
    if let Ok(Some(status)) = child.try_wait()
        && !status.success()
    {
        let mut err_s = String::new();
        if let Some(mut se) = child.stderr.take() {
            let _ = se.read_to_string(&mut err_s);
        }
        let msg = err_s.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Recorder exited immediately");
        anyhow::bail!("Could not access microphone ({msg}). Check System Settings › Privacy & Security › Microphone.");
    }
    Ok(child)
}

pub fn stop_recording(mut child: Child) {
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"q\n");
        let _ = stdin.flush();
        for _ in 0..25 {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    #[cfg(unix)]
    {
        let pid = child.id().to_string();
        let _ = Command::new("kill").args(["-INT", &pid]).status();
        for _ in 0..25 {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub fn transcribe_wav(model_name: &str, wav_path: &Path) -> anyhow::Result<String> {
    if !wav_path.is_file() || wav_path.metadata().map(|m| m.len()).unwrap_or(0) <= 44 {
        anyhow::bail!("No audio was recorded. Check System Settings › Privacy & Security › Microphone for Kiku.");
    }
    let bin = find_whisper_cli().ok_or_else(|| anyhow::anyhow!("whisper-cli not found. Install it in Settings › AI Capabilities."))?;
    let custom_path = Path::new(model_name);
    let model = if custom_path.is_file() {
        custom_path.to_path_buf()
    } else {
        whisper_model_path(model_name)
    };
    if !model.is_file() {
        anyhow::bail!("Whisper model '{model_name}' not downloaded yet. Download or select it in Settings › AI Capabilities.");
    }
    let out = Command::new(bin)
        .arg("-m")
        .arg(&model)
        .arg("-f")
        .arg(wav_path)
        .args(["-nt", "-np"])
        .output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("Transcription failed: {}", err.trim());
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        anyhow::bail!("No speech detected in recording.");
    }
    Ok(text)
}

pub fn format_voice_notes(raw: &str, chat_model: &str) -> String {
    format_voice_notes_with_provider(raw, chat_model, "", "", "", "")
}

pub fn format_voice_notes_with_provider(
    raw: &str,
    chat_model: &str,
    provider: &str,
    api_key: &str,
    api_model: &str,
    base_url: &str,
) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let system = "You are a note-taking formatter. Convert dictated speech into clean, well-structured Markdown notes with a concise `## Heading` when appropriate, bullet points (`- `) for lists, types, or steps, and clean punctuation. Return ONLY the Markdown content with no commentary or code fences.";
    if !provider.is_empty() && provider != "ollama" && !api_key.trim().is_empty() {
        if let Ok(formatted) = cloud_chat(provider, api_key, api_model, base_url, system, trimmed) {
            let clean = formatted.trim();
            if !clean.is_empty() {
                return clean.to_string();
            }
        }
    }
    if !chat_model.is_empty() && ollama_installed_models().is_some() {
        if let Ok(formatted) = ollama_chat(chat_model, system, trimmed) {
            let clean = formatted.trim();
            if !clean.is_empty() {
                return clean.to_string();
            }
        }
    }
    format_transcript_heuristic(trimmed)
}

fn format_transcript_heuristic(raw: &str) -> String {
    let sentences: Vec<&str> = raw
        .split_terminator(['.', '!', '?'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if sentences.is_empty() {
        return raw.to_string();
    }
    if sentences.len() == 1 && !sentences[0].contains(',') {
        return format!("{}.", sentences[0]);
    }

    let mut out = String::new();
    // Derive a clean topic heading from the first 2-4 words if multi-sentence
    if sentences.len() >= 2 {
        let first_words: Vec<&str> = sentences[0].split_whitespace().collect();
        if let Some(topic) = first_words.first() {
            let clean_topic = topic.trim_matches(|c: char| !c.is_alphanumeric());
            if clean_topic.len() >= 3 {
                out.push_str(&format!("## {clean_topic}\n\n"));
            }
        }
    }

    for (idx, sent) in sentences.iter().enumerate() {
        let lower = sent.to_ascii_lowercase();
        if let Some((pos, _)) = ["types of ", "kinds of ", "examples of ", "steps for ", "features of "]
            .iter()
            .find_map(|kw| lower.find(kw).map(|i| (i, kw.len())))
        {
            let before = sent[..pos].trim();
            if !before.is_empty() {
                out.push_str(&format!("{before}.\n\n"));
            }
            let after = sent[pos..].trim();
            let parts: Vec<&str> = after.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
            if parts.len() >= 2 {
                let first_words: Vec<&str> = parts[0].split_whitespace().collect();
                if first_words.len() > 3 {
                    let heading = first_words[..3].join(" ");
                    let first_item = first_words[3..].join(" ");
                    out.push_str(&format!("### {heading}\n\n- {first_item}\n"));
                } else {
                    out.push_str(&format!("### {}\n\n", parts[0]));
                }
                for item in &parts[1..] {
                    out.push_str(&format!("- {item}\n"));
                }
                out.push('\n');
                continue;
            }
        }
        if idx == 0 && sentences.len() >= 2 {
            out.push_str(&format!("{sent}.\n\n"));
        } else {
            out.push_str(&format!("- {sent}.\n"));
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_detects_cpu_and_ram() {
        let specs = DeviceSpecs::detect();
        assert!(!specs.chip.is_empty());
        assert!(specs.cores >= 1);
        assert!(specs.ram_gb >= 1);
        assert!(!specs.recommended_chat_model().is_empty());
        assert!(!specs.recommended_voice_model().is_empty());
    }
}
