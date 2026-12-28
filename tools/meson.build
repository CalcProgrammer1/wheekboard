entry = configure_file(
    copy: true,
    input: 'entry.py',
    output: 'wheekboard-entry',
    install: true,
    install_dir: bindir,
)

test_layout = custom_target('wheekboard-test-layout',
    build_by_default: true,
    # meson doesn't track all inputs, cargo does
    build_always_stale: true,
    output: ['wheekboard-test-layout'],
    console: true,
    command: [cargo_build, cargo_src_dir, cargo_build_dir, get_option('buildtype'),
        '--rename', 'test_layout', '@OUTPUT@', '--bin', 'test_layout']
        + cargo_build_flags,
    install: true,
    install_dir: bindir,
)
