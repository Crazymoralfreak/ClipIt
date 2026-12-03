//! Readers and writers of the formats that travel through the clipboard and
//! through exported files. They take bytes or text and give bytes or text:
//! whatever the input is, they must not panic, and the fuzz targets hold them to it.

pub mod cf_html;
pub mod csv;
pub mod hdrop;
pub mod html;
pub mod rtf;
