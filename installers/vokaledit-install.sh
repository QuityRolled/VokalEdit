#!/bin/bash
set -euo pipefail

# VokalEdit Linux installer wrapper. When the Rust installer binary from the
# release archive sits next to this script, delegate to it (GUI by default,
# --silent for scripts, --uninstall for the uninstall screen). Keep a small
# shell fallback for older archives that do not include the Rust installer.
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
setup="$script_dir/vokaledit-setup-linux-x64"

if [[ -x "$setup" ]]; then
    if [[ $# -eq 0 ]]; then
        exec "$setup" --silent
    fi
    silent=0
    uninstall=0
    for arg in "$@"; do
        case "$arg" in
            -h|--help)
                echo "Usage: ./vokaledit-setup-linux-x64 [--silent|-s] [--dir=FOLDER] [--uninstall] [--purge]"
                echo "       bash install.sh [--uninstall]"
                exit 0
                ;;
            --silent|-s) silent=1 ;;
            --uninstall) uninstall=1 ;;
        esac
    done
    if [[ $uninstall -eq 1 && $silent -eq 0 ]]; then
        exec "$setup" --uninstall --silent "$@"
    fi
    exec "$setup" "$@"
fi

app="$HOME/.local/share/VokalEdit"
bin_dir="$HOME/.local/bin"
desktop_dir="$HOME/.local/share/applications"
bin_link="$bin_dir/vokaledit"
desktop_file="$desktop_dir/vokaledit.desktop"
uninstall_file="$desktop_dir/vokaledit-uninstall.desktop"
uninstall_desktop="$HOME/Desktop/VokalEdit.desktop"

uninstall() {
    rm -f "$bin_link" "$desktop_file" "$uninstall_file" "$uninstall_desktop"
    if [[ -d "$app" ]]; then
        rm -rf "$app"
    fi
    echo "VokalEdit uninstalled. User data was not touched."
    exit 0
}

for arg in "$@"; do
    case "$arg" in
        --uninstall) uninstall ;;
        -h|--help)
            echo "Usage: bash install.sh [--uninstall]"
            exit 0
            ;;
    esac
done

if [[ ! -f "$script_dir/vokaledit" ]]; then
    echo "vokaledit binary is missing next to install.sh" >&2
    exit 1
fi
mkdir -p "$app" "$bin_dir" "$desktop_dir"
cp -f "$script_dir/vokaledit" "$app/vokaledit"
chmod +x "$app/vokaledit"
if [[ -d "$script_dir/std-resources" ]]; then
    rm -rf "$app/std-resources"
    cp -R "$script_dir/std-resources" "$app/std-resources"
fi
for file in LICENSE NOTICE README.md vokaledit-icon.png; do
    if [[ -f "$script_dir/$file" ]]; then
        cp -f "$script_dir/$file" "$app/$file"
    fi
done
ln -sfn "$app/vokaledit" "$bin_link"
icon="$app/vokaledit-icon.png"
if [[ ! -f "$icon" ]]; then
    icon="vokaledit"
fi
cat > "$desktop_file" <<EOF
[Desktop Entry]
Type=Application
Name=VokalEdit
Comment=Cross-platform singing voice editor
Exec="$app/vokaledit" %f
Icon=$icon
Categories=AudioVideo;Audio;Music;
Terminal=false
EOF
echo "VokalEdit installed to $app."
echo "Run it from $bin_link (make sure ~/.local/bin is in PATH)."
