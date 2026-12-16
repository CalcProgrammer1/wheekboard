use rs::tests::check_layout_file;

fn main() -> () {
    let matches = clap::Command::new("wheekboard-test-layout")
        .about("Test keyboard layout for errors. Returns OK or an error message containing further information.")
        .arg(
            clap::Arg::new("INPUT")
                .required(true)
                .help("Yaml keyboard layout file to test")
        )
        .get_matches();
    let m = matches.get_one::<String>("INPUT");

    if check_layout_file(m.unwrap()) == () {
        println!("Test result: OK");
    }
}
