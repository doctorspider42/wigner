use std::collections::HashMap;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};

pub struct Recordings {
    dir: Option<PathBuf>,
    refreshed: Option<Instant>,
    pub files: HashMap<String, PathBuf>,
    pub error: Option<String>,
}

impl Recordings {
    pub fn new() -> Self {
        let dir = std::env::current_exe().ok().and_then(|exe| {
            exe.ancestors().skip(1).find(|p| p.join("assistant.py").is_file())
                .map(|p| p.join("data").join("segments"))
        });
        Self { dir, refreshed: None, files: HashMap::new(), error: None }
    }

    pub fn refresh(&mut self) {
        if self.refreshed.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.refreshed = Some(Instant::now());
        self.files.clear();
        let Some(dir) = &self.dir else { return };
        // The archive uses the same filenames. Prefer the listening copy when available.
        for folder in [dir.clone(), dir.join("odsluch"), dir.join("wtracenia")] {
            let Ok(entries) = folder.read_dir() else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "wav") && entry.file_type().is_ok_and(|t| t.is_file()) {
                    self.files.insert(entry.file_name().to_string_lossy().into_owned(), path);
                }
            }
        }
    }
}

pub fn play(path: &Path) -> Result<(), String> {
    let filename: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // PlaySound opens the file before returning. A second click replaces the current clip.
    if unsafe { PlaySoundW(filename.as_ptr(), std::ptr::null_mut(), SND_FILENAME | SND_ASYNC | SND_NODEFAULT) } == 0 {
        return Err("Nie udało się odtworzyć nagrania.".to_owned());
    }
    Ok(())
}
