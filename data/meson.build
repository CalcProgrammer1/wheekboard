gnome = import('gnome')

#workaround due to https://github.com/mesonbuild/meson/issues/1687
copy_schema = custom_target('copy-gschema-to-builddir',
  input: 'com.gitlab.CalcProgrammer1.Wheekboard.gschema.xml',
  output: 'com.gitlab.CalcProgrammer1.Wheekboard.gschema.xml',
  command: ['cp', '@INPUT@', '@OUTPUT@']
)
schemas = ['com.gitlab.CalcProgrammer1.Wheekboard.gschema.xml']
schemas_compiled = custom_target('schemas-compiled',
  build_by_default: true,
  output: 'gschemas.compiled',
  install: true,
  install_dir: schemasdir,
  command: [find_program('glib-compile-schemas'),
    meson.current_build_dir()
  ],
  depends: [copy_schema]
)
# Install the XML schema file for reference
install_data(schemas, install_dir: schemasdir)

compile_schemas_prog = find_program('glib-compile-schemas', required: false)
if compile_schemas_prog.found()
  test('Validate schema file', compile_schemas_prog,
       args: ['--strict', '--dry-run', meson.current_source_dir()])
endif

squeekboard_resources = gnome.compile_resources(
   'squeekboard-resources',
   'squeekboard.gresources.xml',

   c_name: 'squeekboard',
)

desktopconf = configuration_data()
desktopconf.set('bindir', bindir)

desktop_file = 'wheekboard.desktop'

i18n.merge_file(
    input: configure_file(
      input: desktop_file + '.in.in',
      output: desktop_file + '.in',
      configuration: desktopconf
    ),
    output: desktop_file,
    po_dir: '../po',
    install: true,
    install_dir: desktopdir,
    type: 'desktop'
)

uinput_desktop_file = 'wheekboard-uinput.desktop'

i18n.merge_file(
    input: configure_file(
      input: uinput_desktop_file + '.in.in',
      output: uinput_desktop_file + '.in',
      configuration: desktopconf
    ),
    output: uinput_desktop_file,
    po_dir: '../po',
    install: true,
    install_dir: desktopdir,
    type: 'desktop'
)
