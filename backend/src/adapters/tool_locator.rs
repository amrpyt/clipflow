//! Portable tool discovery: checks `./tools/` next to `clipflow.exe`, then `PATH`, then `%LOCALAPPDATA%`.

use std::path::PathBuf;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsStatus {
    pub yt_dlp: Option<String>,
    pub ffmpeg: Option<String>,
    pub ffprobe: Option<String>,
    pub auto_editor: Option<String>,
    pub deno: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ToolPaths {
    pub yt_dlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub auto_editor: Option<PathBuf>,
    pub deno: Option<PathBuf>,
}

impl ToolPaths {
    pub fn discover() -> Self {
        Self {
            yt_dlp: find_tool("yt-dlp"),
            ffmpeg: find_tool("ffmpeg"),
            ffprobe: find_tool("ffprobe"),
            auto_editor: find_tool("auto-editor"),
            deno: find_tool("deno"),
        }
    }

    pub fn status(&self) -> ToolsStatus {
        ToolsStatus {
            yt_dlp: self
                .yt_dlp
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            ffmpeg: self
                .ffmpeg
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            ffprobe: self
                .ffprobe
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            auto_editor: self
                .auto_editor
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            deno: self.deno.as_ref().map(|p| p.to_string_lossy().into_owned()),
        }
    }

    pub fn missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.yt_dlp.is_none() {
            out.push("yt-dlp");
        }
        if self.ffmpeg.is_none() {
            out.push("ffmpeg");
        }
        if self.ffprobe.is_none() {
            out.push("ffprobe");
        }
        if self.auto_editor.is_none() {
            out.push("auto-editor");
        }
        // yt-dlp 2026+ requires Deno to solve YouTube JS n-challenges reliably across laptops
        // (system Node on PATH may be too old, e.g. Node 14/16/18).
        if self.deno.is_none() {
            out.push("deno");
        }
        out
    }
}

/// Default per-user application data directory (`%LOCALAPPDATA%\ClipFlow` on Windows).
pub fn app_data_root() -> PathBuf {
    #[cfg(windows)]
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(base).join("ClipFlow");
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("clipflow");
    }
    PathBuf::from("clipflow-data")
}

/// Default per-user cache directory for auto-downloaded portable tools (`%LOCALAPPDATA%\ClipFlow\tools`).
pub fn managed_tools_dir() -> PathBuf {
    app_data_root().join("tools")
}

pub(crate) fn pick_newer_binary(
    bundled: Option<PathBuf>,
    managed: Option<PathBuf>,
) -> Option<PathBuf> {
    match (bundled, managed) {
        (Some(b), Some(m)) => {
            let b_mod = std::fs::metadata(&b).and_then(|meta| meta.modified()).ok();
            let m_mod = std::fs::metadata(&m).and_then(|meta| meta.modified()).ok();
            if m_mod > b_mod { Some(m) } else { Some(b) }
        }
        (Some(b), None) => Some(b),
        (None, Some(m)) => Some(m),
        (None, None) => None,
    }
}

pub fn find_tool(base_name: &str) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        format!("{base_name}.exe")
    } else {
        base_name.to_string()
    };

    let bundled = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.to_path_buf()))
        .and_then(|dir| {
            [dir.join("tools").join(&exe_name), dir.join(&exe_name)]
                .into_iter()
                .find(|cand| cand.is_file())
        });
    let managed = managed_tools_dir().join(&exe_name);
    let managed = managed.is_file().then_some(managed);

    if base_name.eq_ignore_ascii_case("yt-dlp") {
        if let Some(best) = pick_newer_binary(bundled, managed) {
            return Some(best);
        }
    } else if let Some(cand) = bundled.or(managed) {
        return Some(cand);
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    #[cfg(windows)]
    {
        for base in [
            std::env::var("LOCALAPPDATA").ok(),
            std::env::var("USERPROFILE").ok(),
        ]
        .into_iter()
        .flatten()
        {
            let candidates = [
                PathBuf::from(&base)
                    .join("Programs")
                    .join(base_name)
                    .join(&exe_name),
                PathBuf::from(&base)
                    .join(".local")
                    .join("bin")
                    .join(&exe_name),
            ];
            for cand in candidates {
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }

    None
}

/// Create a `std::process::Command` that does not flash a console window on Windows
/// and forces UTF-8 stdout/stderr for Python-based tools (`yt-dlp`, `auto-editor`).
pub fn bg_command(program: &std::path::Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    crate::adapters::workspace::apply_tool_process_scratch(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Strip Windows extended verbatim prefixes (`\\?\D:\...` -> `D:\...`,
/// `\\?\UNC\server\share\...` -> `\\server\share\...`) before passing paths to FFmpeg/ffprobe
/// or writing them into FFmpeg concat/filter manifests.
pub fn ffmpeg_friendly_path(path: &std::path::Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// Parse the FFmpeg major version from `ffmpeg -version` output (returns `None` for git/master builds).
pub fn parse_ffmpeg_major_version(version_output: &str) -> Option<u32> {
    let first_line = version_output.lines().next()?;
    let after = first_line.strip_prefix("ffmpeg version ")?;
    let token = after.split_whitespace().next()?;
    let trimmed = token.trim_start_matches(['n', 'v', 'N', 'V']);
    let major_str: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
    if major_str.is_empty() {
        None
    } else {
        major_str.parse::<u32>().ok()
    }
}

/// Detect once per FFmpeg binary path whether it supports `-/filter_complex` (FFmpeg 7.0+ and
/// master/8.1+, where `-filter_complex_script` was removed). Older FFmpeg 4/5/6 installs on
/// system PATH fall back to `-filter_complex_script`.
pub fn ffmpeg_supports_slash_filter_complex(ffmpeg: &std::path::Path) -> bool {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(&supported) = guard.get(ffmpeg)
    {
        return supported;
    }
    let supported = bg_command(ffmpeg)
        .arg("-version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            let text = String::from_utf8_lossy(&o.stdout);
            match parse_ffmpeg_major_version(&text) {
                Some(major) => major >= 7,
                // Git/master/nightly builds are always modern FFmpeg (7+/8+).
                None => true,
            }
        })
        .unwrap_or(true);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(ffmpeg.to_path_buf(), supported);
    }
    supported
}

/// Attach a filtergraph script file to an FFmpeg command, automatically selecting
/// `-/filter_complex` on FFmpeg 7.0+/8.1+/master and `-filter_complex_script` on legacy 4/5/6,
/// with Windows verbatim path sanitization.
pub fn apply_filter_complex_script(cmd: &mut std::process::Command, script_path: &std::path::Path) {
    let flag = if ffmpeg_supports_slash_filter_complex(std::path::Path::new(cmd.get_program())) {
        "-/filter_complex"
    } else {
        "-filter_complex_script"
    };
    cmd.arg(flag).arg(ffmpeg_friendly_path(script_path));
}

pub fn probe_has_audio(ffprobe: &std::path::Path, media: &std::path::Path) -> Option<bool> {
    use crate::adapters::process::BoundedCommand as _;
    let out = bg_command(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "csv=p=0",
        ])
        .arg(ffmpeg_friendly_path(media))
        .bounded_output(30)
        .ok()?;
    Some(!String::from_utf8_lossy(&out.stdout).trim().is_empty())
}

pub fn probe_duration_sec(ffprobe: &std::path::Path, media: &std::path::Path) -> Option<f64> {
    use crate::adapters::process::BoundedCommand as _;
    let out = bg_command(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(ffmpeg_friendly_path(media))
        .bounded_output(30)
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|d| d.is_finite() && *d > 0.0)
}

#[cfg(test)]
mod tests {
    use super::parse_ffmpeg_major_version;

    #[test]
    fn parses_ffmpeg_major_versions_for_filter_complex_compat() {
        assert_eq!(
            parse_ffmpeg_major_version("ffmpeg version 6.1.1-essentials_build-www.gyan.dev"),
            Some(6)
        );
        assert_eq!(
            parse_ffmpeg_major_version("ffmpeg version n8.1-latest-win64-gpl-8.1"),
            Some(8)
        );
        assert_eq!(
            parse_ffmpeg_major_version("ffmpeg version 7.0.2 Copyright (c) 2000-2024"),
            Some(7)
        );
        assert_eq!(
            parse_ffmpeg_major_version("ffmpeg version N-118200-g1234567890-20260401"),
            None
        );
    }

    #[test]
    fn prefers_newer_managed_yt_dlp_over_bundled_copy() {
        let dir = tempfile::tempdir().unwrap();
        let bundled = dir.path().join("bundled-yt-dlp.exe");
        let managed = dir.path().join("managed-yt-dlp.exe");
        std::fs::write(&bundled, b"old").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(40));
        std::fs::write(&managed, b"new").unwrap();
        assert_eq!(
            super::pick_newer_binary(Some(bundled.clone()), Some(managed.clone())),
            Some(managed)
        );
        assert_eq!(
            super::pick_newer_binary(Some(bundled.clone()), None),
            Some(bundled)
        );
    }
}
