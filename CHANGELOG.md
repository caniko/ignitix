# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-18

### Added

- Resolve install targets with caller-controlled Nix evaluation and select SSH routes.
- Build images, check mounted partitions before flashing, and run install, rescue, mount, probe and diagnostic apps through the consumer flake.
- Defer installer reboot until the consumer has enrolled the new host key.
