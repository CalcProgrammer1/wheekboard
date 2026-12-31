gnome = import('gnome')
dbus_src = gnome.gdbus_codegen(
    'sm.puri.OSK0',
    join_paths(meson.project_source_root() / 'data' / 'dbus', 'sm.puri.OSK0.xml')
)

config_h = configure_file(
    input: 'config.h.in',
    output: 'config.h',
    configuration: conf_data
)

sources = [
  config_h,
  'dbus.c',
  'imservice_v1.c',
  'imservice_v2.c',
  'panel.c',
  'popover.c',
  'server-context-service.c',
  'uinput.c',
  'wayland.c',
  '../eek/eek.c',
  '../eek/eek-gtk-keyboard.c',
  '../eek/eek-keyboard.c',
  '../eek/eek-renderer.c',
  '../eek/eek-types.c',
  '../eek/layersurface.c',
  '../eekboard/eekboard-context-service.c',
]

generated_sources = declare_dependency(
  sources: [
    dbus_src,
    wheekboard_resources,
    wl_proto_sources,
  ],
)

cc = meson.get_compiler('c')


libfeedback_dep = dependency('libfeedback-0.0', required: false)
if libfeedback_dep.found()
  add_project_arguments('-DHAVE_LIBFEEDBACK=1', language: 'c')
endif

deps = [
  generated_sources,
  dependency('gio-2.0', version: '>=2.26.0'),
  dependency('gio-unix-2.0'),
  dependency('gnome-desktop-3.0', version: '>=3.0'),
  dependency('gtk+-3.0', version: '>=3.0'),
  dependency('gobject-2.0'),
  dependency('libbsd'),
  libfeedback_dep,
  dependency('wayland-client', version: '>=1.14'),
  dependency('xkbcommon'),
  cc.find_library('m'),
  cc.find_library('rt'),
  cc.find_library('dl'),
  cc.find_library('pthread'),
]

rslibs = custom_target(
    'rslibs',
    build_by_default: true,
    build_always_stale: true,
    output: ['librs.a'],
    install: false,
    console: true,
    command: [cargo_build, cargo_src_dir, cargo_build_dir, get_option('buildtype')] + ['@OUTPUT@', '--lib'] + cargo_build_flags,
)

build_rstests = custom_target(
    'build_rstests',
    build_by_default: false,
    # HACK: this target needs to build before all the tests,
    # but it doesn't produce anything stable.
    # Declaring build_by_default with some random but irrelevant output
    # ensures that it's always built as it should
    build_always_stale: true,
    output: ['src'],
    install: false,
    console: true,
    command: [cargo_script, cargo_src_dir, cargo_build_dir, get_option('buildtype'), 'test', '--no-run'] + cargo_build_flags,
    depends: [rslibs], # no point building tests if the code itself fails
)

test(
    'rstest',
    cargo_script,
    args: [cargo_src_dir, cargo_build_dir, get_option('buildtype'), 'test'] + cargo_build_flags + ['--', '--test-threads=1'],
    env: ['SOURCE_DIR=' + meson.project_source_root(), 'GSETTINGS_SCHEMA_DIR=' + join_paths(meson.project_build_root(), 'data'), 'GSETTINGS_BACKEND=memory'],
    # This is a whole Cargo-based test suite, let it run for a while
    timeout: 900,
    is_parallel: false,
    depends: [build_rstests],
)

libwheekboard = static_library('libwheekboard',
  sources,
  link_with: [rslibs],
  include_directories: [include_directories('..'), include_directories('../eek')],
  dependencies: deps,
  c_args: [
    '-DTHEMESDIR="' + pkgdatadir + '/themes"',
    '-DKEYBOARDSDIR="' + pkgdatadir + '/keyboards"',
    '-DEEKBOARD_COMPILATION=1',
    '-DEEK_COMPILATION=1'],
)

wheekboard = executable('wheekboard',
  'server-main.c',
  link_with: libwheekboard,
  include_directories: [include_directories('..'), include_directories('../eek')],
  dependencies: deps,
  install: true,
  c_args: [
    '-DTHEMESDIR="' + pkgdatadir + '/themes"',
    '-DKEYBOARDSDIR="' + pkgdatadir + '/keyboards"',
    '-DEEKBOARD_COMPILATION=1',
    '-DEEK_COMPILATION=1'],
)

