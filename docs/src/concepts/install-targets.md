# Install Targets

An install target binds host metadata to an install medium and target NixOS
configuration for a host with one or more routes.

Host-first wrappers:

- `install`: `nixos-anywhere` installs
- `smount`: mount existing disko layout via installer media
- `rescue`: mount and reinstall into existing layout
- `probe-hardware`: capture hardware reports
- `disk-diagnose`: boot-media diagnostics
- `unlock-luks`: unlock encrypted targets over verified SSH using a local Iced
  prompt (no passphrase in arguments, environment variables, or files)
- `enroll-tpm2-pin`: guarded TPM2+pcrlock enrollment with masked local
  passphrase and PIN fields

## Boot-media CLI

`install` and `diagnose` expect a consumer flake importing
`ignitix.flakeModules.install-targets` (`report` reads a JSON file or stdin
without evaluating a consumer flake):

```bash
cd /path/to/consumer
nix run github:caniko/ignitix#ignitix-bootmedia -- install usb my-host --build-on split
nix run github:caniko/ignitix#ignitix-bootmedia -- diagnose --flake /path/to/consumer usb my-host --no-mount --json > report.json
nix run github:caniko/ignitix#ignitix-bootmedia -- report report.json
```

`--flake` defaults to the current directory. Run `install` from the consumer
flake checkout directory (omitting `--flake` or passing `--flake .`), because
the generated install wrapper resolves `.#install-<media>` in the caller's
working directory. `install` forwards arguments after `--` to `nixos-anywhere`.
Diagnosis mounts the installed system by default; `--no-mount` probes only live
media. `report -` reads stdin. `diagnose` and `report` accept `--json`.
`diagnose` preserves the collector's exit status even when it prints a valid
failure report.

For local path or `path:` flakes, automatic relative hardware-report paths
resolve under the flake directory. For other flake references, relative report
paths resolve under the caller's directory. Explicit `nixos-anywhere` arguments
always resolve under the caller's directory.

## Routes

Each named route (`lan`, `usb`, `vpn`, etc.) selects a media endpoint
(`mediaEndpoint`) or a field in downstream host metadata (`hostField`).

## Verified bootstrap identity

For public/cloud installs, set
`ignitix.installTargets.<name>.nixosAnywhere.bootstrapHostKey` to the installer's
one-line ED25519 public host key, not the runtime key. Verify first via the
provider console or another independently authenticated channel; reverify if
reboot changes installer keys.

The resolved target pins the key under a route-independent host alias in
immutable `known_hosts`. Install preflights, the engine, hardware probes,
mount/rescue, and `installTargetsResolved` consumers get strict host-key
checking, public-key-only authentication, and fresh SSH. Trust options precede
extra `nixosAnywhere.sshOptions` and media defaults, blocking overrides. The
caller must already have a usable administrative SSH key; pinning a server key
supplies no login credentials.

Ignitix patches pinned `nixos-anywhere` so caller SSH options precede insecure
first-install defaults. The regression check tests legacy defaults and pinned
policy against later conflicts using the real argument parser and `ssh -G`.
Pinning fails closed if kexec changes the server key. Test continuity with your
installer before relying on unattended installs.

Because the default installer phases include `reboot`, omit `reboot` from the
initial phases when finishing setup over verified bootstrap SSH: install without
rebooting, read and enroll the runtime key over verified bootstrap SSH, rekey
runtime secrets, install the refreshed generation, verify recovery, and then
reboot explicitly. A null bootstrap key keeps legacy first-install policy.

`flakeAttr` accepts any `nixosConfigurations` entry, including a cross-build
for the same host on a faster native builder. The selected configuration must
be install-compatible with `nixos-anywhere`. At minimum it needs:

- `config.system.build.toplevel`
- `config.system.build.diskoScript` or `config.system.build.diskoScriptNoDeps`
  (per install-media wrapper options)
- `config.disko.devices.disk` (Ignitix disk preflight)

To install `.#example-host-cross` for `example-host`:

```nix
ignitix.installTargets.example-host.flakeAttr = "example-host-cross";
```

To unlock, supply the route, expected ED25519 fingerprint from the installer
console, and LUKS UUID:

```console
nix run .#unlock-luks -- usb example-host -- \
  --host-key-sha256 SHA256:... \
  --device-uuid 00000000-0000-0000-0000-000000000000 \
  --mapper cryptroot
```

Supply the fingerprint each time: installer media normally generates an
ephemeral SSH host key at boot. Ignitix checks it before prompting and pins the
matching key for SSH.

TPM2+PIN enrollment uses the same route and host-key pinning:

```console
nix run .#enroll-tpm2-pin -- usb example-host -- \
  --host-key-sha256 SHA256:... \
  --device-uuid 00000000-0000-0000-0000-000000000000
```

Install `packages.ignitix-unlock-luks` on the target to provide the default
helper path `/run/current-system/sw/bin/ignitix-unlock-luks`. The remote helper
runs preflight checks and reads credentials from stdin (it never prompts); the
local client prompts only after the remote preflight confirms Secure Boot is
enabled in user mode, a pcrlock policy is present, the UUID names a LUKS2 block
device with a password slot, and no `systemd-tpm2` token is already enrolled.
