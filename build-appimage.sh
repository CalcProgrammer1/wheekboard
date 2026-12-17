#!/usr/bin/env bash
# build-appimage.sh — Build wheekboard as a self-contained AppImage (AppDir + optional .AppImage)
#
# Usage:
#   ./build-appimage.sh                # build AppDir (and .AppImage if appimagetool is present)
#   ./build-appimage.sh --appdir-only  # stop after building the AppDir
#   ./build-appimage.sh --install-deps # install Debian build deps, then build
#
# Tested on: Debian GNU/Linux 13 (trixie), aarch64
set -euo pipefail

# ---------------------------------------------------------------------------
# Configuration
# ---------------------------------------------------------------------------
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_DIR="${SCRIPT_DIR}"
BUILD_DIR="${REPO_DIR}/_build"
APPDIR="${REPO_DIR}/AppDir"
APPNAME="wheekboard"
APP_VERSION="1.44.0-alpha0"
ARCH="$(uname -m)"
MULTIARCH="$(dpkg-architecture -qDEB_HOST_MULTIARCH 2>/dev/null || gcc -dumpmachine)"
APPIMAGE="${REPO_DIR}/${APPNAME}-${APP_VERSION}-${ARCH}.AppImage"
TOOL_ARCH="${ARCH}"
case "${ARCH}" in
    armv7l|armv8l) TOOL_ARCH="armhf" ;;
esac

APPIMAGETOOL="${APPIMAGETOOL:-}"
if [ -z "${APPIMAGETOOL}" ]; then
    for cand in ./appimagetool-"${TOOL_ARCH}".AppImage \
                /usr/local/bin/appimagetool-"${TOOL_ARCH}".AppImage \
                ~/appimagetool-"${TOOL_ARCH}".AppImage; do
        if [ -x "${cand}" ]; then APPIMAGETOOL="${cand}"; break; fi
    done
fi

APP_DIR_ONLY=0
INSTALL_DEPS=0
DEBUG_BUILD=0

for arg in "$@"; do
    case "${arg}" in
        --appdir-only) APP_DIR_ONLY=1 ;;
        --install-deps) INSTALL_DEPS=1 ;;
        --debug) DEBUG_BUILD=1 ;;
        --help|-h)
            echo "Usage: $0 [--appdir-only] [--install-deps] [--debug] [--help]"
            echo "  --appdir-only  Build the AppDir but do not run appimagetool"
            echo "  --install-deps Install Debian build dependencies first"
            echo "  --debug        Build with debug symbols (for gdb backtraces)"
            exit 0
            ;;
        *)
            echo "Unknown argument: ${arg}" >&2
            exit 1
            ;;
    esac
done

# ---------------------------------------------------------------------------
# BTI (Branch Target Identification) for aarch64 Fedora compatibility
# ============================================================================
# Fedora enforces BTI on aarch64; without BTI annotations, bundled Debian
# libraries crash with SIGSEGV at address 0x8 during library init.
# Only enable BTI for aarch64 as it doesn't exist on amd64.
# ============================================================================
if [ "${ARCH}" = "aarch64" ]; then
    export CFLAGS="${CFLAGS:-} -mbranch-protection=bti"
    export CXXFLAGS="${CXXFLAGS:-} -mbranch-protection=bti"
    export RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+bti"
fi

# ---------------------------------------------------------------------------
# Step 0: Install build dependencies (optional)
# ---------------------------------------------------------------------------
if [ "${INSTALL_DEPS}" -eq 1 ]; then
    echo "==> Installing Debian build dependencies"
    if [ "$(id -u)" -ne 0 ]; then
        echo "    --install-deps requires root. Run with sudo or as root." >&2
        exit 1
    fi
    apt-get update
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        adwaita-icon-theme \
        build-essential \
        cargo \
        dconf-gsettings-backend \
        file \
        gettext \
        git \
        hicolor-icon-theme \
        meson \
        ninja-build \
        pkg-config \
        rustc \
        libbsd-dev \
        libfeedback-dev \
        libfuse2 \
        libglib2.0-dev \
        libgtk-3-dev \
        libgnome-desktop-3-dev \
        librsvg2-common \
        libwayland-dev \
        libxkbcommon-dev \
        lsb-release \
        wayland-protocols \
        python3 \
        python3-ruamel.yaml
fi

# ---------------------------------------------------------------------------
# Sanity checks
# ---------------------------------------------------------------------------
command -v meson >/dev/null 2>&1 || { echo "meson not found" >&2; exit 1; }
command -v ninja >/dev/null 2>&1 || { echo "ninja not found" >&2; exit 1; }
command -v cargo >/dev/null 2>&1 || { echo "cargo not found" >&2; exit 1; }
command -v rustc >/dev/null 2>&1 || { echo "rustc not found" >&2; exit 1; }
command -v gcc >/dev/null 2>&1 || { echo "gcc not found" >&2; exit 1; }
command -v pkg-config >/dev/null 2>&1 || { echo "pkg-config not found" >&2; exit 1; }

cd "${REPO_DIR}"

# ---------------------------------------------------------------------------
# Step 1: Configure + build with Meson (release, no tests)
# ---------------------------------------------------------------------------
# Use debugoptimized for debug builds (includes -g symbols), release otherwise
# BTI flags are set conditionally above for aarch64; this just controls debug info level
if [ "${DEBUG_BUILD}" -eq 1 ]; then
    BUILDTYPE="debugoptimized"
    # Ensure cargo includes debug info in Rust code
    export CARGO_PROFILE_RELEASE_DEBUG=2
else
    BUILDTYPE="release"
fi

echo "==> Configuring Meson build (buildtype=${BUILDTYPE})"
rm -rf "${BUILD_DIR}"
meson setup "${BUILD_DIR}" \
    -Dbuildtype="${BUILDTYPE}" \
    -Ddepdatadir=/usr/share \
    -Dtests=false

echo "==> Building wheekboard (release)"
ninja -C "${BUILD_DIR}"

BINARY="${BUILD_DIR}/src/${APPNAME}"
if [ ! -x "${BINARY}" ]; then
    echo "Expected binary not found: ${BINARY}" >&2
    exit 1
fi

echo "==> Binary: ${BINARY} ($(du -h "${BINARY}" | cut -f1))"

# ---------------------------------------------------------------------------
# Step 2: Assemble AppDir
# ---------------------------------------------------------------------------
echo "==> Assembling AppDir at ${APPDIR}"
rm -rf "${APPDIR}"
mkdir -p \
    "${APPDIR}/usr/bin" \
    "${APPDIR}/usr/lib/${MULTIARCH}" \
    "${APPDIR}/usr/share/glib-2.0/schemas" \
    "${APPDIR}/usr/share/applications"

# Copy the built binary
cp -a "${BINARY}" "${APPDIR}/usr/bin/${APPNAME}"

# Provide an icon referenced by the desktop file (avoids appimagetool warning)
if [ -f "${REPO_DIR}/data/icons/keyboard-mode-symbolic.svg" ]; then
    cp -a "${REPO_DIR}/data/icons/keyboard-mode-symbolic.svg" \
        "${APPDIR}/input-keyboard-symbolic.svg"
elif [ -f "${REPO_DIR}/data/icons/input-keyboard-symbolic.svg" ]; then
    cp -a "${REPO_DIR}/data/icons/input-keyboard-symbolic.svg" \
        "${APPDIR}/input-keyboard-symbolic.svg"
fi

# Helper: Bundle shared library dependencies of an ELF binary or .so module
bundle_deps() {
    local target="$1"
    local dst_dir="${APPDIR}/usr/lib/${MULTIARCH}"
    local deps
    deps="$(ldd "${target}" 2>/dev/null | grep -o '/[^ ]*' | sort -u | grep -v 'ld-linux' | grep -v 'libc\.so\|libm\.so\|libdl\.so\|libpthread\.so\|librt\.so\|libresolv\.so\|libnss_.*\.so' || true)"
    while IFS= read -r lib; do
        [ -z "${lib}" ] && continue
        local bname
        bname="$(basename "${lib}")"
        if [ ! -f "${dst_dir}/${bname}" ]; then
            cp -L "${lib}" "${dst_dir}/${bname}" 2>/dev/null || echo "WARNING: failed to copy ${lib}" >&2
        fi
    done <<EOF
${deps}
EOF
}

# Bundle all runtime shared libraries for the main binary
echo "==> Bundling shared libraries"
LD_LIB_PATH="$(ldd "${BINARY}" | grep -o '/[^ ]*' | sort -u | grep -v 'ld-linux' | grep -v 'libc\.so\|libm\.so\|libdl\.so\|libpthread\.so\|librt\.so\|libresolv\.so\|libnss_.*\.so')"
bundle_deps "${BINARY}"
echo "    Bundled $(find "${APPDIR}/usr/lib/${MULTIARCH}" -maxdepth 1 -type f | wc -l) libraries"

# Compile and install the GSettings schema
cp "${REPO_DIR}/data/com.gitlab.CalcProgrammer1.Wheekboard.gschema.xml" \
   "${APPDIR}/usr/share/glib-2.0/schemas/"
glib-compile-schemas "${APPDIR}/usr/share/glib-2.0/schemas"

# Bundle GTK runtime modules (immodules, pixbuf loaders, pango, gio modules)
# plus all transitive shared libraries they dlopen (such as librsvg-2.so.2).
echo "==> Bundling GTK runtime modules"

GTK_MOD_DIR="$(pkg-config --variable=libdir gtk+-3.0)/gtk-3.0/3.0.0"
GTK_MOD_DST="${APPDIR}/usr/lib/${MULTIARCH}/gtk-3.0/3.0.0"
REAL_APPDIR="$(realpath "${APPDIR}")"
if [ -d "${GTK_MOD_DIR}" ]; then
    mkdir -p "${GTK_MOD_DST}"
    cp -a "${GTK_MOD_DIR}/"* "${GTK_MOD_DST}/"
    find "${GTK_MOD_DST}" -name '*.so' | while IFS= read -r mod; do
        bundle_deps "${mod}"
    done
    QUERY_IMMODULES="$(command -v gtk-query-immodules-3.0 || find /usr/lib -name gtk-query-immodules-3.0 2>/dev/null | head -n1)"
    if [ -n "${QUERY_IMMODULES}" ] && [ -x "${QUERY_IMMODULES}" ] && [ -d "${GTK_MOD_DST}/immodules" ]; then
        LD_LIBRARY_PATH="${APPDIR}/usr/lib/${MULTIARCH}" \
            "${QUERY_IMMODULES}" "${GTK_MOD_DST}/immodules/"*.so > "${GTK_MOD_DST}/immodules.cache.in"
        sed -i "s|${REAL_APPDIR}|@APPDIR@|g; s|${APPDIR}|@APPDIR@|g" "${GTK_MOD_DST}/immodules.cache.in"
    fi
fi

PIXBUF_DIR="$(pkg-config --variable=libdir gdk-pixbuf-2.0)/gdk-pixbuf-2.0/2.10.0"
PIXBUF_DST="${APPDIR}/usr/lib/${MULTIARCH}/gdk-pixbuf-2.0/2.10.0"
QUERY_LOADERS="$(pkg-config --variable=gdk_pixbuf_query_loaders gdk-pixbuf-2.0)"

if [ ! -d "${PIXBUF_DIR}/loaders" ]; then
    echo "ERROR: gdk-pixbuf loaders dir not found: ${PIXBUF_DIR}/loaders" >&2
    exit 1
fi

mkdir -p "${PIXBUF_DST}/loaders"
cp -L "${PIXBUF_DIR}/loaders/"*.so "${PIXBUF_DST}/loaders/"
for loader in "${PIXBUF_DST}/loaders/"*.so; do
    bundle_deps "${loader}"
done

if [ ! -x "${QUERY_LOADERS}" ]; then
    echo "ERROR: gdk-pixbuf-query-loaders not found at ${QUERY_LOADERS}" >&2
    exit 1
fi

LD_LIBRARY_PATH="${APPDIR}/usr/lib/${MULTIARCH}" \
GDK_PIXBUF_MODULEDIR="${PIXBUF_DST}/loaders" \
    "${QUERY_LOADERS}" > "${PIXBUF_DST}/loaders.cache.in"

sed -i "s|${REAL_APPDIR}|@APPDIR@|g; s|${APPDIR}|@APPDIR@|g" "${PIXBUF_DST}/loaders.cache.in"

# Fail the build immediately if SVG support is missing from the generated cache
if ! grep -q 'svg' "${PIXBUF_DST}/loaders.cache.in"; then
    echo "ERROR: SVG loader missing from loaders.cache.in (is librsvg2-common installed?)" >&2
    exit 1
fi

PANGO_DIR="$(pkg-config --variable=libdir pango)/pango/1.0"
if [ -d "${PANGO_DIR}" ]; then
    mkdir -p "${APPDIR}/usr/lib/${MULTIARCH}/pango/1.0"
    cp -a "${PANGO_DIR}/"* "${APPDIR}/usr/lib/${MULTIARCH}/pango/1.0/"
fi

GIO_DIR="$(pkg-config --variable=libdir gio-2.0)/gio/modules"
GIO_DST="${APPDIR}/usr/lib/${MULTIARCH}/gio/modules"
if [ -d "${GIO_DIR}" ]; then
    mkdir -p "${GIO_DST}"
    cp -L "${GIO_DIR}/"*.so "${GIO_DST}/" 2>/dev/null || true
    for mod in "${GIO_DST}/"*.so; do
        [ -f "${mod}" ] && bundle_deps "${mod}"
    done
    # Regenerate gio module cache for the AppImage
    # The copied cache may have paths that don't exist inside the AppImage
    if [ -n "$(ls "${GIO_DST}/"*.so 2>/dev/null)" ]; then
        GIO_QUERY_MODULES="$(command -v gio-querymodules || find /usr -name gio-querymodules 2>/dev/null | head -n1)"
        if [ -n "${GIO_QUERY_MODULES}" ] && [ -x "${GIO_QUERY_MODULES}" ]; then
            LD_LIBRARY_PATH="${GIO_DST}:${LD_LIBRARY_PATH:-}" \
                "${GIO_QUERY_MODULES}" "${GIO_DST}" > "${GIO_DST}/giomodule.cache"
        fi
    fi
fi

echo "    Total bundled libraries (including module deps): $(find "${APPDIR}/usr/lib/${MULTIARCH}" -maxdepth 1 -type f | wc -l)"

# Bundle themed icons so GTK finds fallback icons
for DIR in actions devices places; do
    mkdir -p "${APPDIR}/usr/share/icons/hicolor/scalable/${DIR}"
done

# Copy hicolor index.theme so GTK and gtk-update-icon-cache recognize the theme
if [ -f "/usr/share/icons/hicolor/index.theme" ]; then
    cp -a "/usr/share/icons/hicolor/index.theme" \
        "${APPDIR}/usr/share/icons/hicolor/index.theme"
fi

# Copy the app icon for the desktop entry
if [ -f "${REPO_DIR}/data/icons/keyboard-mode-symbolic.svg" ]; then
    for DIR in actions devices places; do
        cp -a "${REPO_DIR}/data/icons/keyboard-mode-symbolic.svg" \
            "${APPDIR}/usr/share/icons/hicolor/scalable/${DIR}/input-keyboard-symbolic.svg"
    done
fi

# Bundle additional icons referenced in keyboard layouts
ICONS_TO_BUNDLE=(
    "key-enter"
    "key-shift"
    "zwj"
    "zwnj"
    "zwsp"
    "keyboard-mode-symbolic"
)

for ICON in "${ICONS_TO_BUNDLE[@]}"; do
    ICON_SRC="${REPO_DIR}/data/icons/${ICON}.svg"
    if [ -f "${ICON_SRC}" ]; then
        for DIR in actions devices places; do
            cp -a "${ICON_SRC}" "${APPDIR}/usr/share/icons/hicolor/scalable/${DIR}/${ICON}.svg"
        done
    else
        echo "WARNING: Icon source not found: ${ICON_SRC}" >&2
    fi
done

# Bundle edit-clear-symbolic from system Adwaita theme
if [ -f "/usr/share/icons/Adwaita/symbolic/actions/edit-clear-symbolic.svg" ]; then
    for DIR in actions devices places; do
        cp -a "/usr/share/icons/Adwaita/symbolic/actions/edit-clear-symbolic.svg" \
            "${APPDIR}/usr/share/icons/hicolor/scalable/${DIR}/edit-clear-symbolic.svg"
    done
fi

# Generate icon theme cache so GTK can find bundled icons
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f "${APPDIR}/usr/share/icons/hicolor" 2>/dev/null || true
fi

# ---------------------------------------------------------------------------
# Step 3: Write AppRun launcher
# ---------------------------------------------------------------------------
echo "==> Writing AppRun"
cat > "${APPDIR}/AppRun" <<'APPRUN'
#!/bin/sh
# AppRun for wheekboard AppImage
# Resolves the AppDir location (works both as an unpacked AppDir and
# as a mounted AppImage under /tmp/.mount_XXXX).
APPDIR="$(cd "$(dirname "$0")" && pwd)"
LIBDIR="$APPDIR/usr/lib/@MULTIARCH@"

# Handle --setup argument
if [ "$1" = "--setup" ]; then
    # Determine the actual AppImage/executable path
    if [ -n "${APPIMAGE:-}" ] && [ -f "$APPIMAGE" ]; then
        APP_ACTUAL_PATH="$APPIMAGE"
    else
        APP_ACTUAL_PATH="$APPDIR/AppRun"
    fi
    
    DESKTOP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    mkdir -p "${DESKTOP_DIR}"
    
    # Copy desktop files from AppDir and update Exec path for AppImage
    if [ -f "${APPDIR}/usr/share/applications/wheekboard.desktop" ]; then
        cp "${APPDIR}/usr/share/applications/wheekboard.desktop" "${DESKTOP_DIR}/wheekboard.desktop"
        # Replace Exec=wheekboard with the actual AppImage path
        sed -i "s|^Exec=wheekboard\$|Exec=${APP_ACTUAL_PATH}|g" "${DESKTOP_DIR}/wheekboard.desktop"
        # Remove NoDisplay=true and OnlyShowIn so the file shows up in application menus
        sed -i '/^NoDisplay=true$/d' "${DESKTOP_DIR}/wheekboard.desktop"
        sed -i '/^OnlyShowIn=/d' "${DESKTOP_DIR}/wheekboard.desktop"
    fi
    if [ -f "${APPDIR}/usr/share/applications/wheekboard-uinput.desktop" ]; then
        cp "${APPDIR}/usr/share/applications/wheekboard-uinput.desktop" "${DESKTOP_DIR}/wheekboard-uinput.desktop"
        # Replace Exec=wheekboard --backend uinput with the actual AppImage path
        sed -i "s|^Exec=wheekboard --backend uinput\$|Exec=${APP_ACTUAL_PATH} --backend uinput|g" "${DESKTOP_DIR}/wheekboard-uinput.desktop"
    fi
    
    echo "Installed desktop files to ${DESKTOP_DIR}"
    exit 0
fi

# Make the bundled GTK3/GLib/Wayland/etc. libraries take precedence.
export LD_LIBRARY_PATH="$LIBDIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

# Make the bundled GSettings schema discoverable.
export GSETTINGS_SCHEMA_DIR="$APPDIR/usr/share/glib-2.0/schemas${GSETTINGS_SCHEMA_DIR:+:$GSETTINGS_SCHEMA_DIR}"

# Make AppDir data (desktop files, icons) discoverable.
export XDG_DATA_DIRS="$APPDIR/usr/share${XDG_DATA_DIRS:+:$XDG_DATA_DIRS}"

# Use the host's dconf backend whenever a D-Bus session bus is available
GIO_MOD_DIR="$LIBDIR/gio/modules"
export GIO_MODULE_DIR="$GIO_MOD_DIR"

if [ -f "$GIO_MOD_DIR/libdconfsettings.so" ] && [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]; then
    export GSETTINGS_BACKEND=dconf
else
    export GSETTINGS_BACKEND=memory
fi

if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -d "${XDG_RUNTIME_DIR}" ] && [ -w "${XDG_RUNTIME_DIR}" ]; then
    CACHE_DIR="${XDG_RUNTIME_DIR}"
else
    CACHE_DIR="/tmp"
fi

# Point GTK at bundled runtime modules (immodules, pixbuf loaders, gio modules)
if [ -d "$LIBDIR/gtk-3.0/3.0.0" ]; then
    export GTK_PATH="$LIBDIR/gtk-3.0"
fi
if [ -f "$LIBDIR/gtk-3.0/3.0.0/immodules.cache.in" ]; then
    IM_CACHE="${CACHE_DIR}/wheekboard-immodules-$$.cache"
    sed "s|@APPDIR@|$APPDIR|g" "$LIBDIR/gtk-3.0/3.0.0/immodules.cache.in" > "$IM_CACHE"
    export GTK_IM_MODULE_FILE="$IM_CACHE"
fi

PIXBUF_BASE="$LIBDIR/gdk-pixbuf-2.0/2.10.0"
if [ -f "$PIXBUF_BASE/loaders.cache.in" ]; then
    RUNTIME_CACHE="${CACHE_DIR}/wheekboard-loaders-$$.cache"
    sed "s|@APPDIR@|$APPDIR|g" "$PIXBUF_BASE/loaders.cache.in" > "$RUNTIME_CACHE"
    export GDK_PIXBUF_MODULEDIR="$PIXBUF_BASE/loaders"
    export GDK_PIXBUF_MODULE_FILE="$RUNTIME_CACHE"
fi

exec "$APPDIR/usr/bin/wheekboard" "$@"
APPRUN
chmod +x "${APPDIR}/AppRun"
sed -i "s|@MULTIARCH@|${MULTIARCH}|g" "${APPDIR}/AppRun"

# ---------------------------------------------------------------------------
# Step 4: Copy desktop files from meson build and adapt for AppImage
# ---------------------------------------------------------------------------
echo "==> Copying desktop files from meson build"

# Copy the main desktop file and adapt Exec path for AppImage
cp "${BUILD_DIR}/data/wheekboard.desktop" \
   "${APPDIR}/usr/share/applications/"
# Replace any /usr/.../wheekboard with wheekboard (AppImage uses relative path)
sed -i 's|^Exec=/.*/wheekboard|Exec=wheekboard|g' \
    "${APPDIR}/usr/share/applications/wheekboard.desktop"

# Copy the uinput desktop file and adapt Exec path for AppImage
cp "${BUILD_DIR}/data/wheekboard-uinput.desktop" \
   "${APPDIR}/usr/share/applications/"
sed -i 's|^Exec=/.*/wheekboard|Exec=wheekboard|g' \
    "${APPDIR}/usr/share/applications/wheekboard-uinput.desktop"

# Create the wheekboard.desktop wrapper for appimagetool (desktop file at AppDir root)
# This is required for appimagetool to create proper desktop integration
# The root desktop file should be user-visible (no NoDisplay, no OnlyShowIn)
cat > "${APPDIR}/wheekboard.desktop" <<'DESKTOP'
[Desktop Entry]
Name=Wheekboard
GenericName=On-Screen Keyboard
Comment=Wayland on-screen virtual keyboard
Exec=wheekboard
Icon=input-keyboard-symbolic
Terminal=false
Type=Application
Categories=Utility;GTK;
Keywords=keyboard;onscreen;wayland;
DESKTOP

# ---------------------------------------------------------------------------
# Step 5: Verify the AppDir runs
# ---------------------------------------------------------------------------
echo "==> Verifying AppRun launches"
"${APPDIR}/AppRun" --help >/dev/null 2>&1 || {
    echo "AppRun failed to launch" >&2
    exit 1
}
echo "    AppDir runs OK"

# Verify all dependencies resolve from bundled libs only
MISSING=0
while IFS= read -r lib; do
    bname="$(basename "${lib}")"
    if [ ! -f "${APPDIR}/usr/lib/${MULTIARCH}/${bname}" ]; then
        echo "MISSING bundled lib: ${bname}" >&2
        MISSING=1
    fi
done <<EOF
${LD_LIB_PATH}
EOF
if [ "${MISSING}" -eq 0 ]; then
    echo "    All runtime libraries are bundled"
else
    exit 1
fi

if [ ! -f "${APPDIR}/usr/lib/${MULTIARCH}/gdk-pixbuf-2.0/2.10.0/loaders.cache.in" ]; then
    echo "ERROR: loaders.cache.in was not generated!" >&2
    exit 1
fi

echo "==> AppDir size: $(du -sh "${APPDIR}" | cut -f1)"

# ---------------------------------------------------------------------------
# Step 6: Build .AppImage (if appimagetool available)
# ---------------------------------------------------------------------------
if [ "${APP_DIR_ONLY}" -eq 1 ]; then
    echo "==> --appdir-only: stopping here. AppDir ready at ${APPDIR}"
    echo "    Run: ${APPDIR}/AppRun"
    exit 0
fi

if [ -z "${APPIMAGETOOL}" ] || [ ! -x "${APPIMAGETOOL}" ]; then
    echo ""
    echo "==> appimagetool not found — skipping .AppImage creation"
    echo "    To build the single-file image, download appimagetool and set APPIMAGETOOL:"
    echo "      wget https://github.com/AppImage/AppImageKit/releases/download/continuous/appimagetool-${TOOL_ARCH}.AppImage"
    echo "      chmod +x appimagetool-${TOOL_ARCH}.AppImage"
    echo "      APPIMAGETOOL=\$PWD/appimagetool-${TOOL_ARCH}.AppImage $0"
    echo ""
    echo "    The AppDir is fully functional: ${APPDIR}/AppRun"
    exit 0
fi

echo "==> Building .AppImage with appimagetool"
"${APPIMAGETOOL}" "${APPDIR}" "${APPIMAGE}"

if [ -f "${APPIMAGE}" ]; then
    chmod +x "${APPIMAGE}"
    echo "==> AppImage created: ${APPIMAGE} ($(du -h "${APPIMAGE}" | cut -f1))"
else
    echo "appimagetool did not produce ${APPIMAGE}" >&2
    exit 1
fi
