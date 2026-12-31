# wheekboard.spec - RPM spec file for wheekboard
# An on-screen keyboard for Wayland
#
# Note: Build uses meson with explicit commands

Name:           wheekboard
Version:        1.45.0~alpha0
Release:        1%{?dist}
Summary:        On-screen keyboard for Wayland

License:        GPLv3+
URL:            https://gitlab.gnome.org/World/Phosh/squeekboard
Source0:        %{name}-%{version}.tar.gz

# Build dependencies for Meson/Rust project
BuildRequires:  meson
BuildRequires:  ninja-build
BuildRequires:  pkgconfig
BuildRequires:  cargo
BuildRequires:  rust

# C library dependencies
BuildRequires:  libbsd
BuildRequires:  libbsd-devel
BuildRequires:  glib2-devel
BuildRequires:  gtk3-devel
BuildRequires:  gnome-desktop3-devel
BuildRequires:  wayland-devel
BuildRequires:  libxkbcommon-devel

# Optional: libfeedback is Purism-specific for haptic feedback
# BuildRequires:  libfeedback-devel

# Additional build deps
BuildRequires:  wayland-protocols-devel

# Runtime dependencies
Requires:       glib2
Requires:       gtk3
Requires:       libxkbcommon
Requires:       python3-gobject
Requires:       hicolor-icon-theme
Requires:       fontconfig

%description
wheekboard is an on-screen keyboard for Wayland, primarily designed for
smartphones, tablets, handhelds, and other devices with touchscreens.

%prep
%autosetup -n %{name}-%{version}

%build
meson setup builddir \
    --prefix=%{_prefix} \
    --libdir=%{_libdir} \
    --buildtype=plain \
    -Dfind_orphans=true \
    --werror
meson compile -C builddir

%install
meson install -C builddir --destdir %{buildroot}
rm -f %{buildroot}%{_datadir}/glib-2.0/schemas/gschemas.compiled
%find_lang %{name}

# Files for main package
%files -f %{name}.lang
%license COPYING
%doc README.md NEWS AUTHORS
%{_bindir}/wheekboard
%{_bindir}/wheekboard-entry
%{_bindir}/wheekboard-test-layout
%{_datadir}/applications/wheekboard.desktop
%{_datadir}/applications/wheekboard-uinput.desktop
%{_datadir}/glib-2.0/schemas/com.gitlab.CalcProgrammer1.Wheekboard.gschema.xml

%changelog
* Wed Dec 30 2026 Adam Honse <calcprogrammer1@gmail.com> - 1.45.0~alpha0-1
  - Consolidate the standard install payload into the wheekboard package
  - Align the RPM version with the 1.45.0-alpha0 upstream version

* Sun Dec 20 2026 Adam Honse <calcprogrammer1@gmail.com> - 1.44.0
  - First Wheekboard release after forking from Squeekboard
  - Added a common API for keyboard backend and implementations for Wayland input_method_v2, Wayland input_method_v1, and uinput
  - Added AppImage build script
  - Scaling is now based on percentage of screen height
  - Setting to pin the keyboard to a specific display
  - New layout overlays Full and Full Compact
  - Settings menu and tray icon for accessing keyboard when hidden
  - Steam-inspired keyboard theme
  - Optional direct evdev haptics backend
  - Improved multitouch support