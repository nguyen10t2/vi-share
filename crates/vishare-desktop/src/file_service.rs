use std::{
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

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

pub(crate) fn missing_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|path| !path.try_exists().unwrap_or(true))
        .cloned()
        .collect()
}

/// Chờ tiến trình mở thư mục kết thúc — gọi từ thread nền, không gọi trên UI thread.
pub(crate) fn open_containing_folder(file: &Path) -> io::Result<()> {
    let folder = file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut command = {
        #[cfg(target_os = "linux")]
        {
            let mut command = Command::new("xdg-open");
            command.arg(folder);
            command
        }
        #[cfg(target_os = "macos")]
        {
            let mut command = Command::new("open");
            command.arg(folder);
            command
        }
        #[cfg(target_os = "windows")]
        {
            let mut command = Command::new("explorer");
            command.arg(folder);
            command
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Không hỗ trợ mở thư mục trên hệ điều hành này",
            ));
        }
    };
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    // explorer trả exit code không đáng tin cậy; Linux/macOS báo lỗi qua status.
    #[cfg(not(target_os = "windows"))]
    if !status.success() {
        let code = status
            .code()
            .map_or_else(|| "không rõ".to_owned(), |code| code.to_string());
        return Err(io::Error::other(format!(
            "Lệnh mở thư mục thoát với mã {code}"
        )));
    }
    #[cfg(target_os = "windows")]
    let _ = status;
    Ok(())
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
        let existing = root.join("vi-share/a.txt");
        std::fs::write(&existing, b"x").unwrap();
        assert!(missing_paths(std::slice::from_ref(&existing)).is_empty());
        std::fs::remove_file(&existing).unwrap();
        assert_eq!(
            missing_paths(std::slice::from_ref(&existing)),
            vec![existing]
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
