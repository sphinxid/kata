#!/usr/bin/env bash
# Makes a .deb or .rpm of programs that are already built.
#
#   packaging/linux/package.sh deb|rpm VERSION KATA KATA_MCP RESULT
#
# VERSION is a tag such as v0.1.0. The .deb has to be made on the Ubuntu the program was built on,
# because the versions of the libraries it asks for are taken from there.
set -euo pipefail

KIND=$1 TAG=$2 KATA=$3 MCP=$4 RESULT=$(realpath -m "$5")
REPO=$(cd "$(dirname "$0")/../.." && pwd)
ID=io.github.kata_editor.Kata
SUMMARY="Word processor for Microsoft Word documents"
ABOUT="Kata opens, edits and saves Word documents (.docx) and shows the pages as they print.
It also reads and writes OpenDocument, RTF, HTML and Markdown files, and opens and exports PDF."
# v0.1.0-rc1 comes before v0.1.0, which packages write as 0.1.0~rc1.
VERSION=${TAG#v}
VERSION=${VERSION//-/\~}

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
ROOT=$WORK/root
LICENSES=$ROOT/usr/share/doc/kata
install -Dm755 "$KATA" "$ROOT/usr/bin/kata"
install -Dm755 "$MCP" "$ROOT/usr/bin/kata-mcp"
cd "$REPO"
install -Dm644 packaging/linux/kata.desktop "$ROOT/usr/share/applications/kata.desktop"
install -Dm644 "packaging/linux/$ID.metainfo.xml" "$ROOT/usr/share/metainfo/$ID.metainfo.xml"
install -Dm644 "packaging/linux/$ID.svg" "$ROOT/usr/share/icons/hicolor/scalable/apps/$ID.svg"
install -Dm644 -t "$LICENSES" README.md LICENSE-MIT LICENSE-APACHE assets/fonts/LICENSES/LIBERATION-OFL.txt
install -Dm644 crates/kata-ui/assets/icons/LICENSE-MIT "$LICENSES/LICENSE-ICONS"
mkdir -p "$(dirname "$RESULT")"

# The libraries for windows and graphics are opened while Kata runs, so no tool finds them by itself.
case $KIND in
deb)
    mkdir -p "$WORK/debian" "$ROOT/DEBIAN"
    touch "$WORK/debian/control"
    LINKED=$(cd "$WORK" && dpkg-shlibdeps -O root/usr/bin/kata | sed -n 's/^shlibs:Depends=//p')
    {
        cat <<CONTROL
Package: kata
Version: $VERSION
Architecture: $(dpkg --print-architecture)
Maintainer: Kata contributors <kata-editor@users.noreply.github.com>
Installed-Size: $(du -sk "$ROOT/usr" | cut -f1)
Section: editors
Priority: optional
Homepage: https://github.com/kata-editor/kata
Depends: $LINKED, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0
Recommends: libegl1, libwayland-egl1, libvulkan1, cups-client, xdg-utils
Suggests: hunspell-en-us, espeak-ng
Description: $SUMMARY
CONTROL
        sed 's/^/ /' <<<"$ABOUT"
    } >"$ROOT/DEBIAN/control"
    cat >"$LICENSES/copyright" <<COPYRIGHT
Kata is licensed under MIT or Apache-2.0, see LICENSE-MIT and LICENSE-APACHE.
The Liberation fonts inside are under the SIL Open Font License, see LIBERATION-OFL.txt.
Most icons on the buttons are from WordCraft under MIT, see LICENSE-ICONS.
COPYRIGHT
    chmod 644 "$LICENSES/copyright"
    dpkg-deb --root-owner-group --build "$ROOT" "$RESULT"
    ;;
rpm)
    cat >"$WORK/kata.spec" <<SPEC
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
Name: kata
Version: $VERSION
Release: 1
Summary: $SUMMARY
License: (MIT OR Apache-2.0) AND MIT AND OFL-1.1
URL: https://github.com/kata-editor/kata
Requires: libX11, libX11-xcb, libXcursor, libXi, libxkbcommon, libxkbcommon-x11, libwayland-client
Recommends: libglvnd-egl, libwayland-egl, vulkan-loader, cups-client, xdg-utils
Suggests: hunspell-en-US, espeak-ng

%description
$ABOUT

%install
mkdir -p %{buildroot}
cp -a "$ROOT/." %{buildroot}

%files
/usr/bin/kata
/usr/bin/kata-mcp
/usr/share/applications/kata.desktop
/usr/share/metainfo/$ID.metainfo.xml
/usr/share/icons/hicolor/scalable/apps/$ID.svg
%doc /usr/share/doc/kata
SPEC
    rpmbuild -bb --define "_topdir $WORK/rpm" --define "_rpmdir $WORK/out" "$WORK/kata.spec"
    cp "$WORK"/out/*/kata-*.rpm "$RESULT"
    ;;
*)
    echo "deb or rpm, not $KIND" >&2
    exit 2
    ;;
esac
