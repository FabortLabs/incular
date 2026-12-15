# incular-hot-reload-example

A small counter to edit while it runs. `cargo incular hot-run` serves it with
the [Dioxus CLI](https://dioxuslabs.com/learn/0.7/getting_started/) for your
desktop platform. Install that once with `cargo install dioxus-cli --locked`,
then run from the repository root, or with no `-p` from this directory:

```text
cargo incular hot-run -p incular-hot-reload-example
```

Click Increment a few times, then change anything marked "try editing" in
`main.rs` and save. The window updates in place and the count is kept.

`cargo incular run -p incular-hot-reload-example` runs the same app without
live patching. Without `cargo incular`, name the platform yourself
(`--windows`, `--macos` or `--linux`):
`dx serve --hot-patch --linux -p incular-hot-reload-example --features hot-reload`.

Live patching works for an app that is a package of its own that no other
workspace crate depends on, which is how every example is laid out.
