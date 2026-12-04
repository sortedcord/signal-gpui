mod model;
mod rpc;
mod settings;
mod store;
mod ui;

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--help"] {
        println!(
            "Usage: signal-gpui [--demo]\n  --demo  Explore the interface without connecting to Signal or saving chat data"
        );
        return Ok(());
    }
    anyhow::ensure!(
        args.is_empty() || args == ["--demo"],
        "Usage: signal-gpui [--demo]"
    );
    ui::run(!args.is_empty())
}
