#!/bin/sh
# Installs the VoxelPort agent for the current user.  curl -fsSL https://cli.voxelport.in/agent/install.sh | sh
set -eu
base="${VOXELPORT_BASE:-https://cli.voxelport.in/agent/download}"
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) file=voxelport-agent-linux-x64 ;;
  Linux-aarch64|Linux-arm64) file=voxelport-agent-linux-arm64 ;;
  *) echo "There is no VoxelPort agent for this system ($(uname -s) $(uname -m))." >&2; exit 1 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
echo "Downloading VoxelPort agent..."
curl -fsSL "$base/$file" -o "$tmp/$file"
curl -fsSL "$base/SHA256SUMS" -o "$tmp/SHA256SUMS"
(cd "$tmp" && grep " $file\$" SHA256SUMS | sha256sum -c - >/dev/null) || { echo "The download did not match its checksum. Nothing was installed." >&2; exit 1; }
dir="$HOME/.local/bin"
mkdir -p "$dir"
chmod 755 "$tmp/$file"
mv "$tmp/$file" "$dir/voxelport-agent"
echo "Installed to $dir/voxelport-agent"
case ":$PATH:" in
  *":$dir:"*) run=voxelport-agent ;;
  *) run="$dir/voxelport-agent" ;;
esac
cat <<EOF

Next:
  $run            link this computer and run your tunnels
  $run install    start it with the computer
EOF
