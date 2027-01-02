// The real CLI server and relay, without building an application's renderer.
// The same modules are mounted in the CLI's local loopback unit tests.
#[path = "../../../src/web/devtools.rs"]
mod devtools;
#[path = "../../../src/web/server.rs"]
mod server;

fn main() {
    let server = server::Server::start_with_devtools(
        server::Site {
            dir: std::env::args().nth(1).expect("site directory").into(),
            base: None,
        },
        Some(0),
        server::Options {
            reload: false,
            hold: None,
            report: Box::new(|_| {}),
        },
        "relay-browser-fixture".into(),
    )
    .unwrap();
    println!("{}", server.url());
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
}
