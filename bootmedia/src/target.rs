//! Resolve install targets and dispatch their consumer-flake apps.

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::process::Command;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallTarget {
    pub flake_uri: String,
    pub target_port: u16,
    pub media: String,
    #[serde(default)]
    pub ssh_options: Vec<String>,
    pub routes: BTreeMap<String, InstallRoute>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallRoute {
    pub target_host: String,
}

pub fn resolve(flake: &str, host: &str) -> Result<InstallTarget> {
    resolve_with(flake, host, |args| {
        let output = Command::new("nix")
            .args(args)
            .output()
            .context("starting nix eval")?;
        ensure!(
            output.status.success(),
            "resolving {flake}#installTargetsResolved for {host:?} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(String::from_utf8(output.stdout)?)
    })
}

// Select one exact attribute, even for names containing dots or quotes.
pub(crate) fn select_key(name: &str) -> Result<String> {
    let json = serde_json::to_string(name)?;
    let literal = serde_json::to_string(&json)?.replace("${", "\\${");
    Ok(format!(
        "(builtins.getAttr (builtins.fromJSON {literal}) targets)"
    ))
}

/// The caller may admit evaluations through its own resource scheduler.
pub fn resolve_with(
    flake: &str,
    host: &str,
    eval: impl FnOnce(&[&str]) -> Result<String>,
) -> Result<InstallTarget> {
    validate_flake(flake)?;
    let select = format!("targets: {}", select_key(host)?);
    let output = eval(&[
        "eval",
        "--json",
        "--apply",
        &select,
        &format!("{flake}#installTargetsResolved"),
    ])?;
    serde_json::from_str(&output)
        .with_context(|| format!("parsing installTargetsResolved for {host:?}"))
}

impl InstallTarget {
    pub fn ssh_args(&self, route: &str) -> Result<Vec<String>> {
        let destination = &self
            .routes
            .get(route)
            .with_context(|| format!("unknown install route {route:?}"))?
            .target_host;
        ensure!(
            !destination.is_empty() && !destination.starts_with('-'),
            "invalid SSH target"
        );
        let mut args = vec!["-p".into(), self.target_port.to_string()];
        for opt in &self.ssh_options {
            args.push("-o".into());
            args.push(opt.clone());
        }
        args.push(destination.clone());
        Ok(args)
    }
}

#[derive(Clone, Copy)]
pub enum App {
    Install,
    Diagnose,
    Rescue,
    Mount,
    Probe,
    UnlockLuks,
    EnrollTpm2Pin,
}

impl App {
    pub fn name(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Diagnose => "disk-diagnose",
            Self::Rescue => "rescue",
            Self::Mount => "smount",
            Self::Probe => "probe-hardware",
            Self::UnlockLuks => "unlock-luks",
            Self::EnrollTpm2Pin => "enroll-tpm2-pin",
        }
    }
}

pub fn app_command(flake: &str, app: App, route: &str, host: &str) -> Result<Command> {
    let target = resolve(flake, host)?;
    ensure!(
        target.routes.contains_key(route),
        "unknown route {route:?} for {host:?}; available routes: {}",
        target.routes.keys().cloned().collect::<Vec<_>>().join(", ")
    );
    wrapper_command(flake, app, route, host, &target.flake_uri)
}

fn wrapper_command(
    flake: &str,
    app: App,
    route: &str,
    host: &str,
    target_flake: &str,
) -> Result<Command> {
    let name = app.name();
    let mut command = Command::new("nix");
    command.args(["run", &format!("{flake}#{name}"), "--", route, host]);
    if matches!(app, App::Install | App::Diagnose | App::Mount | App::Rescue) {
        let attr = target_flake
            .strip_prefix(".#")
            .filter(|attr| !attr.is_empty())
            .with_context(|| {
                format!("expected a relative target flake URI, got {target_flake:?}")
            })?;
        command.args(["--flake", &format!("{flake}#{attr}")]);
    }
    if matches!(app, App::Install) {
        let local = flake
            .strip_prefix("path:")
            .map(|path| path.split('?').next().unwrap_or(path))
            .or_else(|| {
                (matches!(flake, "." | "..")
                    || ["/", "./", "../"]
                        .iter()
                        .any(|prefix| flake.starts_with(prefix)))
                .then_some(flake)
            });
        if let Some(root) = local {
            command.env("IGNITIX_HARDWARE_REPORT_ROOT", root);
        }
    }
    Ok(command)
}

fn validate_flake(flake: &str) -> Result<()> {
    ensure!(
        !flake.is_empty() && !flake.starts_with('-') && !flake.contains('#'),
        "--flake must be a flake reference without an output fragment"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_and_unlock_wrappers_do_not_accept_a_flake_override() {
        for app in [App::Probe, App::UnlockLuks, App::EnrollTpm2Pin] {
            let command = wrapper_command(".", app, "usb", "board", ".#custom").unwrap();
            assert_eq!(
                command.get_args().collect::<Vec<_>>(),
                ["run", &format!(".#{}", app.name()), "--", "usb", "board"]
            );
        }
    }

    #[test]
    fn route_selection_preserves_options_and_rejects_option_like_hosts() {
        let t = resolve_with(".", "test.server", |args| {
            assert_eq!(args.last(), Some(&".#installTargetsResolved"));
            Ok(r##"{"flakeUri":".#server","targetPort":2222,"media":"usb","sshOptions":["BatchMode=yes"],"routes":{"lan":{"targetHost":"root@server"},"bad":{"targetHost":"-V"}}}"##.into())
        }).unwrap();
        assert_eq!(
            t.ssh_args("lan").unwrap(),
            ["-p", "2222", "-o", "BatchMode=yes", "root@server"]
        );
        assert!(t.ssh_args("bad").is_err());
        assert!(t.ssh_args("missing").is_err());
    }

    #[test]
    fn wrappers_use_the_consumer_configuration_without_changing_directory() {
        for (app, output) in [(App::Install, "install"), (App::Diagnose, "disk-diagnose")] {
            let cmd = wrapper_command("path:/consumer", app, "lan", "host", ".#custom").unwrap();
            assert_eq!(
                cmd.get_args().collect::<Vec<_>>(),
                [
                    "run",
                    &format!("path:/consumer#{output}"),
                    "--",
                    "lan",
                    "host",
                    "--flake",
                    "path:/consumer#custom"
                ]
            );
            assert!(cmd.get_current_dir().is_none());
            assert_eq!(
                cmd.get_envs()
                    .find(|(name, _)| *name == "IGNITIX_HARDWARE_REPORT_ROOT")
                    .and_then(|(_, value)| value)
                    .and_then(|value| value.to_str()),
                matches!(app, App::Install).then_some("/consumer")
            );
        }
    }
}
