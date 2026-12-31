# Third-party software in Aditech ECU Studio

Aditech ECU Studio is MIT licensed. It is built with these open-source Rust crates
(permissive licenses such as MIT, Apache-2.0, BSD, Zlib, BSL-1.0, Unicode-3.0 and MPL-2.0):

- eframe / egui / egui_plot (MIT OR Apache-2.0); egui's built-in fonts are under OFL-1.1 and the Ubuntu Font Licence 1.0
- rusqlite with bundled SQLite (MIT; SQLite is public domain)
- serialport (MPL-2.0; used unmodified as a library)
- roxmltree, serde, serde_json, thiserror, zip, sha1, sha2, md-5, crc32fast, rfd, image, chrono, windows-sys (MIT OR Apache-2.0)

- reqwest, tokio, futures, hyper, rustls (MIT, Apache-2.0, ISC), ring (Apache-2.0 AND ISC), regex, flate2 (MIT OR Apache-2.0)

The bundled ECU database index holds facts about files in public repositories (names, sizes,
hashes, identification numbers, stated licenses). It contains none of the files.

The OBD-II trouble-code table and Thai descriptions were written for this program.
No ECU files, map definitions or manufacturer data are included.
