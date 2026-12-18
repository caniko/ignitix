# Changelog

## [Unreleased]

## [0.2.0] - 2026-12-18

- Resolve install targets with caller-controlled Nix evaluation and select SSH routes.
- Build images, check mounted partitions before flashing, and run install, rescue, mount, probe and diagnostic apps through the consumer flake.
- Defer installer reboot until the consumer has enrolled the new host key.
