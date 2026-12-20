//! Local code block execution runner for Kiku's editor.
//! Runs supported language snippets in a temporary directory on a background
//! thread with a 15-second timeout and captures stdout/stderr/exit status.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_OUTPUT_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct CodeRunResult {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub exit_code: Option<i32>,
}

#[derive(Clone, Debug)]
pub enum CodeRunState {
    Running,
    Done(CodeRunResult),
}

fn normalize_lang(lang: &str) -> String {
    lang.trim().to_ascii_lowercase()
}

pub fn is_runnable(lang: &str) -> bool {
    matches!(
        normalize_lang(lang).as_str(),
        "python"
            | "py"
            | "python3"
            | "javascript"
            | "js"
            | "mjs"
            | "typescript"
            | "ts"
            | "bash"
            | "sh"
            | "zsh"
            | "shell"
            | "java"
            | "c"
            | "cpp"
            | "c++"
            | "cxx"
            | "rust"
            | "rs"
            | "go"
            | "golang"
            | "dart"
            | "ruby"
            | "rb"
            | "php"
            | "swift"
    )
}

fn merged_path() -> String {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path_os) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_os));
    }
    #[cfg(not(windows))]
    {
        for p in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
            dirs.push(PathBuf::from(p));
        }
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join(".cargo/bin"));
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join(".volta/bin"));
            dirs.push(home.join(".bun/bin"));
            dirs.push(home.join(".deno/bin"));
            dirs.push(home.join(".fnm/aliases/default/bin"));
            dirs.push(home.join(".sdkman/candidates/java/current/bin"));
            dirs.push(home.join("go/bin"));
            let nvm = home.join(".nvm/versions/node");
            if let Ok(entries) = std::fs::read_dir(&nvm) {
                let mut vers: Vec<PathBuf> = entries.flatten().map(|e| e.path().join("bin")).collect();
                vers.sort();
                vers.reverse();
                dirs.extend(vers);
            }
        }
        if let Ok(entries) = std::fs::read_dir("/opt/homebrew/opt") {
            for e in entries.flatten() {
                let bin = e.path().join("bin");
                if bin.is_dir() {
                    dirs.push(bin);
                }
            }
        }
    }
    let mut unique = Vec::new();
    for d in dirs {
        if !unique.contains(&d) {
            unique.push(d);
        }
    }
    std::env::join_paths(unique)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn find_bin(names: &[&str], path_env: &str) -> Option<PathBuf> {
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    for name in names {
        let with_ext = if cfg!(windows) && !name.ends_with(".exe") && !name.ends_with(".cmd") {
            format!("{name}{suffix}")
        } else {
            (*name).to_string()
        };
        for dir in std::env::split_paths(path_env) {
            let cand = dir.join(&with_ext);
            if cand.is_file() {
                return Some(cand);
            }
            #[cfg(windows)]
            {
                let cmd = dir.join(format!("{name}.cmd"));
                if cmd.is_file() {
                    return Some(cmd);
                }
            }
        }
    }
    None
}

fn extract_java_class_name(code: &str) -> String {
    for line in code.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") {
            continue;
        }
        for kw in ["public class ", "class "] {
            if let Some(rest) = trimmed.strip_prefix(kw) {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
                    .collect();
                if !name.is_empty() {
                    return name;
                }
            } else if let Some(idx) = trimmed.find(kw) {
                let rest = &trimmed[idx + kw.len()..];
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
                    .collect();
                if !name.is_empty() {
                    return name;
                }
            }
        }
    }
    "Main".to_string()
}

fn truncate_output(mut s: String) -> String {
    if s.len() > MAX_OUTPUT_BYTES {
        let mut end = MAX_OUTPUT_BYTES;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
        s.push_str("\n… [output truncated]");
    }
    s
}

fn run_cmd_with_timeout(
    bin: &Path,
    args: &[&str],
    cwd: &Path,
    path_env: &str,
    started: Instant,
) -> CodeRunResult {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .current_dir(cwd)
        .env("PATH", path_env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return CodeRunResult {
                ok: false,
                stdout: String::new(),
                stderr: format!("Failed to start {}: {e}", bin.display()),
                duration_ms: started.elapsed().as_millis() as u64,
                exit_code: None,
            };
        }
    };

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let out_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let err_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err("Execution timed out after 15s".to_string());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => break Err(format!("Process error: {e}")),
        }
    };

    let stdout = truncate_output(out_thread.join().unwrap_or_default());
    let mut stderr = truncate_output(err_thread.join().unwrap_or_default());
    let duration_ms = started.elapsed().as_millis() as u64;

    match status {
        Ok(st) => CodeRunResult {
            ok: st.success(),
            stdout: stdout.trim_end().to_string(),
            stderr: stderr.trim_end().to_string(),
            duration_ms,
            exit_code: st.code(),
        },
        Err(msg) => {
            if !stderr.is_empty() {
                stderr.push('\n');
            }
            stderr.push_str(&msg);
            CodeRunResult {
                ok: false,
                stdout: stdout.trim_end().to_string(),
                stderr,
                duration_ms,
                exit_code: None,
            }
        }
    }
}

fn missing_runtime(name: &str, started: Instant) -> CodeRunResult {
    CodeRunResult {
        ok: false,
        stdout: String::new(),
        stderr: format!("'{name}' was not found in PATH. Install it to run this language."),
        duration_ms: started.elapsed().as_millis() as u64,
        exit_code: None,
    }
}

pub fn run_code(lang: &str, code: &str) -> CodeRunResult {
    let started = Instant::now();
    let path_env = merged_path();
    let dir = std::env::temp_dir().join(format!("kiku-run-{}", uuid::Uuid::new_v4()));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return CodeRunResult {
            ok: false,
            stdout: String::new(),
            stderr: format!("Failed to create temp directory: {e}"),
            duration_ms: 0,
            exit_code: None,
        };
    }

    let res = run_in_dir(&normalize_lang(lang), code, &dir, &path_env, started);
    let _ = std::fs::remove_dir_all(&dir);
    res
}

fn run_in_dir(lang: &str, code: &str, dir: &Path, path_env: &str, started: Instant) -> CodeRunResult {
    match lang {
        "python" | "py" | "python3" => {
            let Some(bin) = find_bin(&["python3", "python"], path_env) else {
                return missing_runtime("python3", started);
            };
            let file = dir.join("script.py");
            if let Err(e) = std::fs::write(&file, code) {
                return io_err(e, started);
            }
            run_cmd_with_timeout(&bin, &["script.py"], dir, path_env, started)
        }
        "javascript" | "js" | "mjs" => {
            let Some(bin) = find_bin(&["node", "bun", "deno"], path_env) else {
                return missing_runtime("node", started);
            };
            let file = dir.join("script.mjs");
            if let Err(e) = std::fs::write(&file, code) {
                return io_err(e, started);
            }
            if bin.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("deno")) {
                run_cmd_with_timeout(&bin, &["run", "--allow-all", "script.mjs"], dir, path_env, started)
            } else {
                run_cmd_with_timeout(&bin, &["script.mjs"], dir, path_env, started)
            }
        }
        "typescript" | "ts" => {
            let file = dir.join("script.ts");
            if let Err(e) = std::fs::write(&file, code) {
                return io_err(e, started);
            }
            if let Some(bun) = find_bin(&["bun"], path_env) {
                run_cmd_with_timeout(&bun, &["script.ts"], dir, path_env, started)
            } else if let Some(deno) = find_bin(&["deno"], path_env) {
                run_cmd_with_timeout(&deno, &["run", "--allow-all", "script.ts"], dir, path_env, started)
            } else if let Some(tsx) = find_bin(&["tsx"], path_env) {
                run_cmd_with_timeout(&tsx, &["script.ts"], dir, path_env, started)
            } else {
                missing_runtime("bun / deno / tsx", started)
            }
        }
        "bash" | "sh" | "zsh" | "shell" => {
            let shell_name = if lang == "zsh" { "zsh" } else if lang == "sh" { "sh" } else { "bash" };
            let Some(bin) = find_bin(&[shell_name, "sh"], path_env) else {
                return missing_runtime(shell_name, started);
            };
            let file = dir.join("script.sh");
            if let Err(e) = std::fs::write(&file, code) {
                return io_err(e, started);
            }
            run_cmd_with_timeout(&bin, &["script.sh"], dir, path_env, started)
        }
        "java" => {
            let Some(javac) = find_bin(&["javac"], path_env) else {
                return missing_runtime("javac", started);
            };
            let Some(java) = find_bin(&["java"], path_env) else {
                return missing_runtime("java", started);
            };
            let cls = extract_java_class_name(code);
            let filename = format!("{cls}.java");
            if let Err(e) = std::fs::write(dir.join(&filename), code) {
                return io_err(e, started);
            }
            let comp = run_cmd_with_timeout(&javac, &[&filename], dir, path_env, started);
            if !comp.ok {
                return comp;
            }
            run_cmd_with_timeout(&java, &["-cp", ".", &cls], dir, path_env, started)
        }
        "c" => {
            let Some(cc) = find_bin(&["clang", "gcc", "cc"], path_env) else {
                return missing_runtime("clang / gcc", started);
            };
            if let Err(e) = std::fs::write(dir.join("main.c"), code) {
                return io_err(e, started);
            }
            let out_bin = dir.join("main_bin");
            let out_str = out_bin.to_string_lossy().into_owned();
            let comp = run_cmd_with_timeout(&cc, &["main.c", "-o", &out_str], dir, path_env, started);
            if !comp.ok {
                return comp;
            }
            run_cmd_with_timeout(&out_bin, &[], dir, path_env, started)
        }
        "cpp" | "c++" | "cxx" => {
            let Some(cxx) = find_bin(&["clang++", "g++", "c++"], path_env) else {
                return missing_runtime("clang++ / g++", started);
            };
            if let Err(e) = std::fs::write(dir.join("main.cpp"), code) {
                return io_err(e, started);
            }
            let out_bin = dir.join("main_bin");
            let out_str = out_bin.to_string_lossy().into_owned();
            let comp = run_cmd_with_timeout(&cxx, &["-std=c++17", "main.cpp", "-o", &out_str], dir, path_env, started);
            if !comp.ok {
                return comp;
            }
            run_cmd_with_timeout(&out_bin, &[], dir, path_env, started)
        }
        "rust" | "rs" => {
            let Some(rustc) = find_bin(&["rustc"], path_env) else {
                return missing_runtime("rustc", started);
            };
            if let Err(e) = std::fs::write(dir.join("main.rs"), code) {
                return io_err(e, started);
            }
            let out_bin = dir.join("main_bin");
            let out_str = out_bin.to_string_lossy().into_owned();
            let comp = run_cmd_with_timeout(&rustc, &["main.rs", "-o", &out_str], dir, path_env, started);
            if !comp.ok {
                return comp;
            }
            run_cmd_with_timeout(&out_bin, &[], dir, path_env, started)
        }
        "go" | "golang" => {
            let Some(go) = find_bin(&["go"], path_env) else {
                return missing_runtime("go", started);
            };
            if let Err(e) = std::fs::write(dir.join("main.go"), code) {
                return io_err(e, started);
            }
            run_cmd_with_timeout(&go, &["run", "main.go"], dir, path_env, started)
        }
        "dart" => {
            let Some(dart) = find_bin(&["dart"], path_env) else {
                return missing_runtime("dart", started);
            };
            if let Err(e) = std::fs::write(dir.join("main.dart"), code) {
                return io_err(e, started);
            }
            run_cmd_with_timeout(&dart, &["run", "main.dart"], dir, path_env, started)
        }
        "ruby" | "rb" => {
            let Some(ruby) = find_bin(&["ruby"], path_env) else {
                return missing_runtime("ruby", started);
            };
            if let Err(e) = std::fs::write(dir.join("script.rb"), code) {
                return io_err(e, started);
            }
            run_cmd_with_timeout(&ruby, &["script.rb"], dir, path_env, started)
        }
        "php" => {
            let Some(php) = find_bin(&["php"], path_env) else {
                return missing_runtime("php", started);
            };
            if let Err(e) = std::fs::write(dir.join("script.php"), code) {
                return io_err(e, started);
            }
            run_cmd_with_timeout(&php, &["script.php"], dir, path_env, started)
        }
        "swift" => {
            let Some(swift) = find_bin(&["swift"], path_env) else {
                return missing_runtime("swift", started);
            };
            if let Err(e) = std::fs::write(dir.join("main.swift"), code) {
                return io_err(e, started);
            }
            run_cmd_with_timeout(&swift, &["main.swift"], dir, path_env, started)
        }
        _ => CodeRunResult {
            ok: false,
            stdout: String::new(),
            stderr: format!("Running '{lang}' is not supported yet."),
            duration_ms: started.elapsed().as_millis() as u64,
            exit_code: None,
        },
    }
}

fn io_err(e: std::io::Error, started: Instant) -> CodeRunResult {
    CodeRunResult {
        ok: false,
        stdout: String::new(),
        stderr: format!("I/O error: {e}"),
        duration_ms: started.elapsed().as_millis() as u64,
        exit_code: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_runnable_languages_and_java_class() {
        assert!(is_runnable("Java"));
        assert!(is_runnable("python"));
        assert!(is_runnable("Rust"));
        assert!(!is_runnable("mermaid"));
        assert!(!is_runnable("plain"));

        assert_eq!(
            extract_java_class_name("public class HelloWorld {\n  public static void main(String[] args) {}\n}"),
            "HelloWorld"
        );
        assert_eq!(extract_java_class_name("class Demo {}"), "Demo");
        assert_eq!(extract_java_class_name("int x = 1;"), "Main");
    }

    #[test]
    fn runs_shell_snippet() {
        let res = run_code("sh", "echo hello_kiku");
        assert!(res.ok, "stderr: {}", res.stderr);
        assert_eq!(res.stdout, "hello_kiku");
    }
}
