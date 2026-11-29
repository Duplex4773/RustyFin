use rustyfin_jellyfin_fixture::Fixture;
fn main() -> std::io::Result<()> {
    let port = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "48096".into())
        .parse()
        .map_err(std::io::Error::other)?;
    let server = Fixture::bind(([127, 0, 0, 1], port).into())?;
    for name in ["east", "west"] {
        println!(
            "{}   user {name}   password fixture-password",
            server.url(name)
        );
    }
    loop {
        std::thread::park();
    }
}
