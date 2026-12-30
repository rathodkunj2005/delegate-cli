#!/bin/sh
# Installs or updates delegate on macOS and Linux. Nothing needs sudo.
#   DELEGATE_BIN      where to put it (default ~/.local/bin)
#   DELEGATE_VERSION  a tag such as v0.2.0 (default: the newest)
#   DELEGATE_FROM     a folder that already holds the downloads
set -eu

repo="rathodkunj2005/delegate-cli"
bin="${DELEGATE_BIN:-$HOME/.local/bin}"
version="${DELEGATE_VERSION:-}"

fail() { echo "delegate: $1" >&2; exit 1; }

case "$(uname -s)" in
    Darwin) system=macos ;;
    Linux) system=linux ;;
    *) fail "This script is for macOS and Linux. On Windows use install.ps1." ;;
esac
case "$(uname -m)" in
    arm64 | aarch64) chip=arm64 ;;
    x86_64 | amd64) chip=x64 ;;
    *) fail "There is no build for $(uname -m)." ;;
esac
# A shell under Rosetta calls an Apple chip x86_64.
if [ "$system" = macos ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = 1 ]; then chip=arm64; fi
file="delegate-$system-$chip.tar.gz"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fetch() {
    if [ -n "${DELEGATE_FROM:-}" ]; then cp "$DELEGATE_FROM/$1" "$work/$1"; return; fi
    if [ -n "$version" ]; then page="download/$version"; else page="latest/download"; fi
    if curl -fsSL "https://github.com/$repo/releases/$page/$1" -o "$work/$1" 2>/dev/null; then return; fi
    # While the repository is private, only a signed-in gh can read it.
    command -v gh >/dev/null 2>&1 || fail "The download needs GitHub's gh command: https://cli.github.com, then gh auth login."
    gh release download $version --repo "$repo" --pattern "$1" --dir "$work" --clobber || fail "$1 could not be downloaded. Is gh signed in with access to $repo?"
}

echo "Downloading $file"
fetch "$file"
fetch SHA256SUMS
wanted="$(awk -v f="$file" '$2 == f { print $1 }' "$work/SHA256SUMS")"
if command -v sha256sum >/dev/null 2>&1; then got="$(sha256sum "$work/$file")"; else got="$(shasum -a 256 "$work/$file")"; fi
[ -n "$wanted" ] && [ "$wanted" = "${got%% *}" ] || fail "The download does not match its checksum. Nothing was installed."
tar -xzf "$work/$file" -C "$work"
"$work/delegate" version >/dev/null || fail "This build does not run here. Nothing was installed."

name=delegate
# The Mac app's own command is a link with the same name. It stays.
if [ -L "$bin/delegate" ]; then name=delegate-cli; fi
updating=; if [ -e "$bin/$name" ]; then updating=yes; fi
mkdir -p "$bin"
cp "$work/delegate" "$bin/.$name.new"
chmod 755 "$bin/.$name.new"
mv -f "$bin/.$name.new" "$bin/$name"

echo "Installed $("$bin/$name" version) as $bin/$name"
# The background service still runs the old program. Agents keep working while it restarts.
if [ "$updating" ]; then "$bin/$name" shutdown >/dev/null 2>&1 || true; fi
if [ "$name" != delegate ]; then echo "$bin/delegate belongs to another program, so this one is called $name."; fi
case ":$PATH:" in
    *":$bin:"*) echo "Run: $name" ;;
    *) echo "Add it to your PATH, then open a new terminal and run $name:"; echo "  echo 'export PATH=\"$bin:\$PATH\"' >> ~/.$(basename "${SHELL:-sh}")rc" ;;
esac
