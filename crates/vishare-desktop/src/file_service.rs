use std::{io, path::PathBuf};

pub(crate) fn receive_destination(
    downloads: Option<PathBuf>,
    filename: &str,
) -> io::Result<PathBuf> {
    if !vishare_core::protocol::is_safe_filename(filename) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Tên file không hợp lệ",
        ));
    }
    let downloads = downloads.ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "Không tìm thấy thư mục Downloads")
    })?;
    let directory = downloads.join("vi-share");
    std::fs::create_dir_all(&directory)?;
    let name: String = filename
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim_end_matches(['.', ' ']);
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    let name = if name.is_empty() {
        "file".to_owned()
    } else if reserved {
        format!("_{name}")
    } else {
        name.to_owned()
    };
    Ok(directory.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn destination_validates_and_creates_directory() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "vishare-destination-{}-{unique}",
            std::process::id()
        ));
        assert!(receive_destination(None, "a.txt").is_err());
        assert!(receive_destination(Some(root.clone()), "../escape").is_err());
        assert!(!root.exists());
        assert_eq!(
            receive_destination(Some(root.clone()), "CON.txt").unwrap(),
            root.join("vi-share/_CON.txt")
        );
        assert_eq!(
            receive_destination(Some(root.clone()), "a:b?.txt").unwrap(),
            root.join("vi-share/a_b_.txt")
        );
        let blocked = root.join("blocked");
        std::fs::write(&blocked, b"x").unwrap();
        assert!(receive_destination(Some(blocked), "a.txt").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
