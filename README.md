# Lumeris Client

Game client for **Emil Chronicle Online**, written in Rust. It connects to a
[Lumeris](https://github.com/lumeris-eco/Lumeris) server.

The game data is not included: you need a folder with the game.

## Play

1. Download the file for your computer from [Releases](https://github.com/lumeris-eco/Lumeris-Client/releases).
2. Put it in your game folder, the one with `data` in it. On a Mac, open the `.dmg` and drag
   **Lumeris Client** there.
3. Open it.

It also works from any other place: then it asks for the game folder the first time.

The program is not signed yet, so your system asks before it opens it the first time. On a Mac, allow it
under System Settings > Privacy & Security.

## Build

```sh
cargo run --release -p eco-client -- "/path/to/the/game"
```

## Status

Still in development.
