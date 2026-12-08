# Corrosint

An OSINT (Open Source Intelligence) toolkit written in Rust. Investigations are
built as node graphs: every node is a [Rhai](https://rhai.rs/book/) script that
searches a source, transforms results or shows them (for example on a map), and
nodes are wired together in the GUI.

## Crates

| Crate                                 | Description                                         |
| ------------------------------------- | --------------------------------------------------- |
| [`corrosint-core`](crates/core)       | Graph model, type checker, executor and script host |
| [`corrosint-gui`](crates/gui)         | Node editor to build and run graphs                 |
| [`corrosint-console`](crates/console) | Headless people search using the same script nodes  |

The nodes live in [`scripts/`](scripts); see [its README](scripts/README.md) to
write new ones.

```sh
cargo run -p corrosint-gui
cargo run -p corrosint-console
```

## The name

*Corrosint* is a blend of **corrosion** and **OSINT**. Corrosion is a nod to
Rust, the language the project is written in. Like rust spreading through
metal, the tool works its way through public sources to bring up what lies
beneath the surface.
