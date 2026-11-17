use std::path::Path;

fn main() {
    write_song_list();
    tauri_build::build()
}

/// Playlist of the burn music player: every `.mp3` in `app/ui/mp3/`, sorted.
/// New songs only need to be copied there (the frontend embeds the folder).
fn write_song_list() {
    let dir = Path::new("../ui/mp3");
    println!("cargo:rerun-if-changed=../ui/mp3");
    let mut songs: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.to_ascii_lowercase().ends_with(".mp3"))
                .collect()
        })
        .unwrap_or_default();
    songs.sort_by_key(|n| n.to_lowercase());
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("songs.rs");
    std::fs::write(out, format!("pub const SONGS: &[&str] = &{songs:?};\n")).unwrap();
}
