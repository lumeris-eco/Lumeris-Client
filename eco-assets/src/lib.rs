//! Pembaca aset client ECO: byte -> data. Tidak ada window, GPU, atau audio device di sini.
//!
//! [`archive`] membuka `.hed`/`.dat`; modul lain membaca isi satu entry.

pub mod anim;
pub mod archive;
pub mod asf;
pub mod attr;
pub mod dgp;
pub mod eef;
pub mod effect;
pub mod ese;
pub mod hsc;
mod lzw;
pub mod map;
pub mod mapobj;
pub mod mof;
pub mod mrb;
pub mod node;
pub mod props;
mod read;
pub mod spr;
pub mod ssp;
pub mod table;
pub mod tex;
pub mod vc;
pub mod wav;
pub mod wcd;
pub mod wma;
