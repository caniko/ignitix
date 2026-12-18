//! Run the selected consumer flake's operator apps without shell interpolation.
use crate::target::App;
use anyhow::{Context, Result};
use std::path::Path;
use std::process::{Command, Output};

pub fn app_args(app: App, route: &str, host: &str, args: Vec<String>) -> Vec<String> {
    let mut argv = Vec::with_capacity(args.len() + 5);
    argv.extend([
        "run".into(),
        format!(".#{}", app.name()),
        "--".into(),
        route.into(),
        host.into(),
    ]);
    argv.extend(args);
    argv
}

pub fn diagnose(
    root: &Path,
    route: &str,
    host: &str,
    no_mount: bool,
    flake: Option<&str>,
    args: &[String],
) -> Result<Output> {
    diagnose_command(route, host, no_mount, flake, args)
        .current_dir(root)
        .output()
        .context("failed to spawn nix")
}

fn diagnose_command(
    route: &str,
    host: &str,
    no_mount: bool,
    flake: Option<&str>,
    args: &[String],
) -> Command {
    let mut argv = app_args(App::Diagnose, route, host, Vec::new());
    if no_mount {
        argv.push("--no-mount".into());
    }
    if let Some(flake) = flake {
        argv.push("--flake".into());
        argv.push(flake.into());
    }
    // disk-diagnose accepts wrapper options, not a second passthrough separator.
    let mut command = Command::new("nix");
    command.args(argv).args(args);
    command
}

/// Defer reboot until the caller has enrolled and verified the installed host key.
pub fn split_off_reboot_phase(args: &[String]) -> (Vec<String>, bool) {
    let mut out = args.to_vec();
    let scan_start = out
        .iter()
        .position(|a| a == "--")
        .map(|i| i + 1)
        .unwrap_or(out.len());

    let mut saw_phases = false;
    let mut user_wants_reboot = false;
    let mut i = scan_start;
    while i < out.len() {
        if out[i] == "--phases"
            && let Some(value) = out.get(i + 1).cloned()
        {
            let (kept, had_reboot) = strip_reboot_from_phases(&value);
            out[i + 1] = kept;
            saw_phases = true;
            user_wants_reboot |= had_reboot;
            i += 2;
            continue;
        }
        if let Some(value) = out[i].strip_prefix("--phases=") {
            let (kept, had_reboot) = strip_reboot_from_phases(value);
            out[i] = format!("--phases={kept}");
            saw_phases = true;
            user_wants_reboot |= had_reboot;
        }
        i += 1;
    }

    if saw_phases {
        return (out, user_wants_reboot);
    }

    if !out.iter().any(|a| a == "--") {
        out.push("--".into());
    }
    out.push("--phases".into());
    out.push("kexec,disko,install".into());
    (out, true)
}

fn strip_reboot_from_phases(phases: &str) -> (String, bool) {
    let mut had_reboot = false;
    let kept: Vec<&str> = phases
        .split(',')
        .filter(|p| {
            if *p == "reboot" {
                had_reboot = true;
                false
            } else {
                true
            }
        })
        .collect();
    (kept.join(","), had_reboot)
}

pub fn restore_passthrough_separator(args: &[String]) -> Vec<String> {
    if args.is_empty() || args.iter().any(|arg| arg == "--") {
        return args.to_vec();
    }

    let mut out = Vec::with_capacity(args.len() + 1);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--flake" | "--build-on" => {
                out.push(args[i].clone());
                if let Some(value) = args.get(i + 1) {
                    out.push(value.clone());
                    i += 2;
                } else {
                    i += 1;
                }
            }
            "--help" | "-h" => {
                out.extend_from_slice(&args[i..]);
                return out;
            }
            _ => {
                out.push("--".to_string());
                out.extend_from_slice(&args[i..]);
                return out;
            }
        }
    }

    out
}

pub fn extract_last_json_object(stdout: &[u8]) -> Option<&[u8]> {
    let mut in_string = false;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut start = None;
    let mut last_span = None;

    for (idx, byte) in stdout.iter().copied().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
                continue;
            }
            match byte {
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }

        match byte {
            b'"' => in_string = true,
            b'{' => {
                if depth == 0 {
                    start = Some(idx);
                }
                depth += 1;
            }
            b'}' => {
                if depth == 0 {
                    continue;
                }
                depth -= 1;
                if depth == 0
                    && let Some(begin) = start
                {
                    last_span = Some((begin, idx + 1));
                }
            }
            _ => {}
        }
    }

    last_span.map(|(begin, end)| &stdout[begin..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnosis_passes_wrapper_options_after_the_host() {
        let args = ["--build-on".into(), "local".into(), "--with-smount".into()];
        let command = diagnose_command("lan", "board", false, Some(".#board"), &args);
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [
                "run",
                ".#disk-diagnose",
                "--",
                "lan",
                "board",
                "--flake",
                ".#board",
                "--build-on",
                "local",
                "--with-smount",
            ]
        );
    }

    #[test]
    fn repeated_phase_options_cannot_reboot_before_enrollment() {
        let args = [
            "--build-on",
            "local",
            "--phases",
            "install,reboot",
            "--phases=disko,reboot",
        ]
        .map(String::from);
        let (safe, reboot) = split_off_reboot_phase(&restore_passthrough_separator(&args));
        assert!(reboot);
        assert_eq!(
            safe,
            [
                "--build-on",
                "local",
                "--",
                "--phases",
                "install",
                "--phases=disko"
            ]
        );
    }
}
