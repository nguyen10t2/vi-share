use std::{io, path::PathBuf};

use gpui::{Context, PathPromptOptions, div, prelude::*, px, relative, rgb};

use super::{Command, Desktop, button, card, progress::ActiveProgress, style, title};

fn receive_destination(downloads: Option<PathBuf>, filename: &str) -> io::Result<PathBuf> {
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

fn progress_card(heading: &'static str, progress: &ActiveProgress) -> gpui::Div {
    let mut track = div()
        .w_full()
        .h(px(8.))
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(style::BORDER));
    if let Some(fraction) = progress.fraction() {
        track = track.child(
            div()
                .h_full()
                .w(relative(fraction))
                .rounded_full()
                .bg(rgb(style::ACCENT)),
        );
    }
    card()
        .child(title(heading))
        .child(track)
        .child(style::text(progress.label()))
}

impl Desktop {
    fn choose_file(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            let result = prompt.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            this.send(Command::SendFile(path));
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(e)) => this.status = format!("Lỗi chọn file: {e}"),
                    Err(e) => this.status = format!("Lỗi chọn file: {e}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn accept(&mut self, file_id: u64, filename: &str, cx: &mut Context<Self>) {
        // shortcut: dirs uses ~/Downloads on macOS; use a native lookup if configurable locations are required.
        match receive_destination(dirs::download_dir(), filename) {
            Ok(destination) => {
                self.send(Command::AcceptFile {
                    file_id,
                    destination,
                });
                self.status = "Đang gửi yêu cầu nhận…".into();
            }
            Err(error) => self.status = format!("Không thể chuẩn bị nơi lưu: {error}"),
        }
        cx.notify();
    }

    pub(super) fn render_transfer(
        &mut self,
        mut root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        if self.paired && self.sending.is_none() {
            root = root.child(card().child(title("TRUYỀN FILE")).child(button(
                "send",
                "Chọn file để gửi",
                cx.listener(|this, _, _, cx| this.choose_file(cx)),
            )));
        }
        if let Some(progress) = &self.sending {
            root = root.child(progress_card("ĐANG GỬI", progress));
        }
        if let Some((_, progress)) = &self.receiving {
            root = root.child(progress_card("ĐANG NHẬN", progress));
        }
        for (id, filename, size) in &self.incoming {
            let id = *id;
            let filename = filename.clone();
            let label = format!("File đến: {filename} ({size} bytes)");
            root = root.child(
                card()
                    .child(title("FILE ĐANG CHỜ"))
                    .child(style::text(label))
                    .child(button(
                        ("accept", id),
                        "Chấp nhận",
                        cx.listener(move |this, _, _, cx| this.accept(id, &filename, cx)),
                    ))
                    .child(button(
                        ("reject", id),
                        "Từ chối",
                        cx.listener(move |this, _, _, cx| {
                            this.send(Command::RejectFile { file_id: id });
                            this.incoming.retain(|item| item.0 != id);
                            cx.notify();
                        }),
                    )),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_validates_and_creates_directory() {
        let root = std::env::temp_dir().join(format!("vishare-destination-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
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
