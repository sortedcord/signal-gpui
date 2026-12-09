mod media;
mod model;
mod rpc;
mod settings;
mod store;
mod ui;

fn main() -> anyhow::Result<()> {
    const USAGE: &str = "Usage: signal-gpui [--demo | --experimental-images]";
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--help"] {
        println!(
            "{USAGE}\n  --demo  Explore the interface offline\n  --experimental-images  Receive normal JPEG/PNG with an explicitly configured patched SIGNAL_CLI"
        );
        return Ok(());
    }
    let demo = args == ["--demo"];
    let images = args == ["--experimental-images"];
    anyhow::ensure!(args.is_empty() || demo || images, "{USAGE}");
    anyhow::ensure!(
        !images || std::env::var_os("SIGNAL_CLI").is_some_and(|value| !value.is_empty()),
        "--experimental-images requires SIGNAL_CLI to point to the patched backend"
    );
    ui::run(demo, images)
}
