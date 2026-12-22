//! Pembaca aset client ECO: byte -> data. Tidak ada window, GPU, atau audio device di sini.
//!
//! [`archive`] membuka `.hed`/`.dat`; modul lain membaca isi satu entry.

pub mod anim;
pub mod archive;
pub mod asf;
pub mod attr;
mod lzw;
pub mod mrb;
pub mod props;
pub mod table;
pub mod tex;
pub mod wav;
pub mod wma;
