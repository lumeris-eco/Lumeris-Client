//! Pembaca aset client ECO: byte -> data. Tidak ada window, GPU, atau audio device di sini.
//!
//! [`archive`] membuka `.hed`/`.dat`; modul lain membaca isi satu entry.

pub mod archive;
mod lzw;
pub mod mrb;
pub mod props;
