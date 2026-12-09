# vendor

## softbuffer

softbuffer 0.4.8, as on crates.io, with one change: on Wayland its buffers are
`Argb8888`, not `Xrgb8888` (`src/backends/wayland/buffer.rs`, the two lines marked
`Kel:`). So the window's alpha reaches the screen, and Kel's glass shows on Linux
under Wayland as under X11. Kel sets every pixel's alpha (`Glass::finish`, or solid
with the glass off), so nothing else is see-through.

softbuffer's next release has it (`AlphaMode`, `Surface::configure`): then this
copy goes, with `[patch.crates-io]` in Cargo.toml. MIT or Apache-2.0, as softbuffer
(`softbuffer/LICENSE-*`).
