//! Resolve a target, media name or package, then flash a verified whole disk.
use crate::target::select_key;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Keep evaluation admission and result-link ownership with the caller.
pub fn build_image(
    requested: &str,
    mut eval: impl FnMut(&[&str]) -> Result<Option<String>>,
    build: impl FnOnce(&str, &str, &str) -> Result<PathBuf>,
) -> Result<PathBuf> {
    let mut lookup = |table: &str, name: &str, field: &str| {
        let select = format!("targets: {}.{field}", select_key(name)?);
        eval(&["eval", "--raw", "--apply", &select, table])
    };
    let target = lookup(".#installTargetsResolved", requested, "media")?;
    let media = target.as_deref().unwrap_or(requested);
    let resolved = lookup(".#installMediaResolved", media, "packageName")?;
    let package = resolved.as_deref().unwrap_or(media);
    let output = build(media, package, &package_attr(package)?)?;
    find_image(&output)
}

fn package_attr(package: &str) -> Result<String> {
    // Nix's installable parser splits on dots outside quotes. Unlike a Nix
    // expression this grammar cannot encode a literal quote in a segment.
    ensure!(
        !package.contains(['"', '^']) && !package.contains("{system}"),
        "invalid package attribute {package:?}"
    );
    Ok(format!(".#packages.{{system}}.\"{package}\""))
}

/// Find the first image artefact under `<out_path>/sd-image` or `<out_path>/iso`.
pub fn find_image(out_path: &Path) -> Result<PathBuf> {
    let mut images: Vec<PathBuf> = Vec::new();
    for directory in ["sd-image", "iso"] {
        let dir = out_path.join(directory);
        if !dir.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.ends_with(".img") || name.ends_with(".img.zst") || name.ends_with(".iso") {
                images.push(entry.path());
            }
        }
    }
    images.sort();
    images
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("no image files found under {}", out_path.display()))
}

#[derive(Debug, Deserialize)]
struct Listing {
    blockdevices: Vec<Disk>,
}

#[derive(Debug, Deserialize)]
pub struct Disk {
    pub path: String,
    #[serde(rename = "type")]
    kind: String,
    pub rm: Option<bool>,
    pub size: Option<String>,
    pub model: Option<String>,
    pub tran: Option<String>,
    #[serde(default)]
    mountpoints: Vec<Option<String>>,
    #[serde(default)]
    children: Vec<Disk>,
}

impl Disk {
    fn mounts<'a>(&'a self, out: &mut Vec<&'a str>) {
        out.extend(
            self.mountpoints
                .iter()
                .flatten()
                .map(String::as_str)
                .filter(|s| !s.is_empty()),
        );
        for child in &self.children {
            child.mounts(out);
        }
    }
}

fn inspect(device: &str) -> Result<Disk> {
    let output = Command::new("lsblk")
        .args([
            "--json",
            "-o",
            "PATH,NAME,TYPE,RM,SIZE,MODEL,TRAN,MOUNTPOINTS",
            "--",
            device,
        ])
        .output()
        .context("inspect flash target")?;
    ensure!(
        output.status.success(),
        "lsblk: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let mut listing: Listing =
        serde_json::from_slice(&output.stdout).context("failed to parse lsblk output")?;
    ensure!(
        listing.blockdevices.len() == 1,
        "expected one device for {device}"
    );
    let disk = listing.blockdevices.pop().context("device not found")?;
    ensure!(
        disk.kind == "disk",
        "expected a whole-disk device, got type '{}' for {device}",
        disk.kind
    );
    Ok(disk)
}

#[derive(Debug)]
pub enum FlashStep<'a> {
    Validate,
    Unmount(&'a str),
    Write,
    Reread,
}

/// The confirmation callback must authorize the target before any privileged operation.
pub fn flash(
    image: &Path,
    device: &str,
    unmount: bool,
    confirm: impl FnOnce(&Disk) -> Result<()>,
    mut progress: impl FnMut(FlashStep<'_>),
) -> Result<()> {
    let disk = inspect(device)?;
    let mut mounts = Vec::new();
    disk.mounts(&mut mounts);
    mounts.sort_unstable_by(|a, b| b.cmp(a));
    mounts.dedup();
    ensure!(
        unmount || mounts.is_empty(),
        "Refusing to flash because mounted partitions were found: {}. re-run with --unmount to unmount them automatically",
        mounts.join(", ")
    );
    confirm(&disk)?;
    let sudo = |args: &[&str]| -> Result<()> {
        let status = Command::new("sudo")
            .args(args)
            .status()
            .context("run sudo")?;
        ensure!(status.success(), "sudo {} failed with {status}", args[0]);
        Ok(())
    };
    progress(FlashStep::Validate);
    sudo(&["--validate"])?;
    for mount in mounts {
        progress(FlashStep::Unmount(mount));
        sudo(&["umount", "--", mount])?;
    }
    let current = inspect(device)?;
    let mut remaining = Vec::new();
    current.mounts(&mut remaining);
    ensure!(
        current.path == disk.path && remaining.is_empty(),
        "target changed or still mounted: {device}"
    );
    progress(FlashStep::Write);
    let path = image.to_str().context("non-utf8 image path")?;
    if image.extension().is_some_and(|ext| ext == "zst") {
        sudo(&[
            "bash",
            "-o",
            "pipefail",
            "-c",
            r#"zstd -d -c -- "$1" | dd of="$2" bs=4M conv=fsync status=progress"#,
            "flash",
            path,
            device,
        ])?;
    } else {
        sudo(&[
            "dd",
            &format!("if={path}"),
            &format!("of={device}"),
            "bs=4M",
            "conv=fsync",
            "status=progress",
        ])?;
    }
    progress(FlashStep::Reread);
    let _ = sudo(&["blockdev", "--rereadpt", device]);
    let _ = sudo(&["udevadm", "settle"]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_keys_do_not_select_nested_attributes() {
        assert_eq!(
            select_key("test.server").unwrap(),
            r#"(builtins.getAttr (builtins.fromJSON "\"test.server\"") targets)"#
        );
        assert_eq!(
            package_attr("usb.v2").unwrap(),
            ".#packages.{system}.\"usb.v2\""
        );
        assert!(package_attr("usb\".other").is_err());
    }

    #[test]
    fn nested_mapper_mounts_prevent_overwriting_a_busy_disk() {
        let disk: Disk = serde_json::from_str(r#"{"path":"/dev/example","type":"disk","children":[{"path":"/dev/example1","type":"part","children":[{"path":"/dev/mapper/data","type":"crypt","mountpoints":[null,"/data"]}]}]}"#).unwrap();
        let mut mounts = Vec::new();
        disk.mounts(&mut mounts);
        assert_eq!(mounts, ["/data"]);
    }
}
