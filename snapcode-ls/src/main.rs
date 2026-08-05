fn main() -> anyhow::Result<()> {
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("snapcode-ls {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--themes" => {
                for theme in snapcode_ls::highlight::available_themes() {
                    println!("{theme}");
                }
                return Ok(());
            }
            other => {
                eprintln!("snapcode-ls: ignoring unknown argument {other:?}");
            }
        }
    }

    snapcode_ls::server::run()
}
