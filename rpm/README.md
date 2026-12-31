# RPM Packaging for wheekboard

This directory contains the RPM spec file for building wheekboard packages.

## Files

- `wheekboard.spec` - RPM spec file for building wheekboard packages

## Building RPMs with GitLab CI

The project's GitLab CI automatically builds RPM packages for x86_64 and aarch64
 architectures using Fedora's build environment.

To build RPMs locally on Fedora:

```sh
# Install build dependencies
sudo dnf install rpm-build rpmdevtools meson ninja-build

# Set up RPM build environment
rpmdev-setuptree

# Create source tarball
tar -czf ~/rpmbuild/SOURCES/wheekboard-1.45.0~alpha0.tar.gz --transform "s/^./wheekboard-1.45.0~alpha0/" .

# Copy spec file
mkdir -p ~/rpmbuild/SPECS
cp rpm/wheekboard.spec ~/rpmbuild/SPECS/

# Build the RPM
rpmbuild -bb ~/rpmbuild/SPECS/wheekboard.spec

# RPM will be in ~/rpmbuild/RPMS/<arch>/
```

## Package Contents

### wheekboard package
- `wheekboard` - The on-screen keyboard binary
- `wheekboard-entry` - A wrapper script for entering text
- `wheekboard-test-layout` - A tool for testing keyboard layouts
- Normal and uinput desktop files and GNOME schema
- `%{_datadir}/wheekboard/keyboards/` - Directory for custom keyboard layouts
- `%{_datadir}/wheekboard/themes/` - Directory for custom themes

### Dependencies

#### Build Dependencies
- meson, ninja-build, pkgconfig
- cargo, rustc
- libbsd, libbsd-devel
- glib2-devel, gtk3-devel, gnome-desktop3-devel
- wayland-devel, libxkbcommon-devel
- wayland-protocols

#### Runtime Dependencies
- glib2, gtk3, libxkbcommon
- hicolor-icon-theme, fontconfig
(* libfeedback is optionally available for Purism haptic feedback *)