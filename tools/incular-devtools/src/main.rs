//! Standalone Incular DevTools, built with Incular itself.
//!
//! The inspector retains data rows, not widget rows. A 100k-node target thus
//! keeps a compact id/depth index while the retained sliver viewport creates
//! only rows near the viewport.

fn main() -> std::process::ExitCode {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|arg| arg == "--version") {
        if args.next().is_none() {
            println!(concat!("incular-devtools ", env!("CARGO_PKG_VERSION")));
            return std::process::ExitCode::SUCCESS;
        }
        eprintln!("--version takes no other arguments");
        return std::process::ExitCode::from(2);
    }
    incular_devtools_ui::run()
}
