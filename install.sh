#!/usr/bin/env bash
# Builds the dms-toolkit binaries, installs them to ~/.local/bin, links the DMS plugins,
# and enables the memory-recording timer. Safe to run again to upgrade.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
bin_dir="$HOME/.local/bin"
unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
plugin_dir="${XDG_CONFIG_HOME:-$HOME/.config}/dms/plugins"

command -v cargo >/dev/null || { echo "cargo not found: install rustup or the rust package" >&2; exit 1; }

echo ">> building"
cargo build --release --quiet --manifest-path "$here/Cargo.toml"

echo ">> installing binaries to $bin_dir"
for b in dms-clean dms-webapp dms-focus dms-doctor; do
    install -Dm755 "$here/target/release/$b" "$bin_dir/$b"
done

for s in dms-extras dms-wallfit dms-shot; do install -Dm755 "$here/bin/$s" "$bin_dir/$s"; done

echo ">> linking plugins into $plugin_dir"
mkdir -p "$plugin_dir"
for p in "$here"/plugins/*/; do
    name="$(basename "$p")"
    ln -sfn "${p%/}" "$plugin_dir/$name"
done

install -Dm644 "$here/systemd/dms-doctor-record.service" "$unit_dir/dms-doctor-record.service"
install -Dm644 "$here/systemd/dms-doctor-record.timer" "$unit_dir/dms-doctor-record.timer"
systemctl --user daemon-reload
systemctl --user enable --now dms-doctor-record.timer >/dev/null

if command -v dms >/dev/null; then
    dms ipc call plugin-scan scan >/dev/null 2>&1 || true
    sleep 2
    for p in "$here"/plugins/*/; do
        dms ipc call plugins enable "$(basename "$p")" >/dev/null 2>&1 || true
    done
fi
echo ">> done. Add 'Disk Guardian' to the bar in DMS Settings; type > or wp in the launcher."
