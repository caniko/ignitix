# Ignitix

<!-- simit:badges:start -->

[![CI](https://img.shields.io/badge/CI-managed-2088ff)](.github/workflows/ci.yaml) [![docs](https://img.shields.io/badge/docs-enabled-6f42c1)](docs) [![crates.io](https://img.shields.io/badge/crates.io-publishable-f46623)](https://crates.io/crates/ignitix-bootmedia)

<!-- simit:badges:end -->

`ignitix` keeps NixOS install policy with downstream infrastructure code. This
reusable Nix flake provides board-specific installer images, flake-parts media
definitions, library helpers, and host-first wrappers for `nixos-anywhere`
installs, mount, rescue, and hardware probes.

## Quick Start

Add `ignitix` and import its install-media module:

```nix
{
  inputs = {
    flake-parts.url = "github:hercules-ci/flake-parts";
    ignitix.url = "git+https://github.com/caniko/ignitix.git";
    nixpkgs.follows = "ignitix/nixpkgs";
    nixos-anywhere.follows = "ignitix/nixos-anywhere";
  };

  outputs = inputs:
    inputs.flake-parts.lib.mkFlake { inherit inputs; } {
      systems = [ "aarch64-linux" "x86_64-linux" ];
      imports = [
        inputs.ignitix.flakeModules."install-media"
      ];
    };
}
```

From an Ignitix checkout, build the bundled fixture image:

```sh
nix build .#example-rockpro64
```

## ROCKPro64

The ROCKPro64 NixOS module and installer catalog entry support headless
bootstrap with serial console, USB-C gadget networking, and `nixos-anywhere` wrappers.

`lib.catalog.rockpro64Installer` defaults to a point-to-point `10.55.0.0/24`
USB-C gadget link. The default synthetic, locally administered `02:63:61:6e:*`
MAC addresses are safe for one installer per USB link. Override `usbGadget` for
other layouts.

On first install, target wrappers skip SSH host-key files by default.
For cloud/public bootstrap, set
`ignitix.installTargets.<name>.nixosAnywhere.bootstrapHostKey` to the installer's
ED25519 public key, verified via the provider console or another independently
authenticated channel. The resolved target pins one identity across declared
routes and ports. Installs, probes, mounts, and downstream key readers get
immutable `known_hosts`, strict checking, key-only authentication, and fresh SSH.
Read the runtime key over verified bootstrap SSH; enroll it separately.

Bootstrap trust precedes extra `nixosAnywhere.sshOptions`. Media wrappers honor
explicit caller trust before first-install defaults. Ignitix patches pinned
`nixos-anywhere`: SSH defaults came first, so OpenSSH ignored explicit
`StrictHostKeyChecking=yes`. `nixos-anywhere-ssh-options` checks effective
OpenSSH configuration with the real argument parser;
`install-target-bootstrap-trust` checks the resolved target and public-key file.
Null bootstrap identity keeps legacy first-install behavior. These checks do not
prove an actual install, kexec identity continuity, or runtime-key enrollment.
Verifying those requires an integration VM.

Bootswain reads ROCKPro64 boot logs on board `TXD` and sends U-Boot commands
on `RXD`.

## Development

```sh
nix develop
nix flake check
nix build .#site
nix build .#docs
```

`.#site` builds the Plinth website and `.#docs` builds the mdBook documentation.

## License

Apache License, Version 2.0, or MIT license, at your option.
