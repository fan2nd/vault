//! Local, human-readable managed files. Database identity never depends on the display name.
use crate::{
    model::{Attachment, FileRecord},
    store::Store,
};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
pub const MAX_UPLOAD: usize = 64 * 1024 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Upload {
    pub owner_id: String,
    pub title: String,
    pub folder: String,
    pub filename: String,
    #[serde(default)]
    pub purpose: String,
}
fn component(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name != "."
            && name != ".."
            && name.trim() == name
            && !name.ends_with('.'),
        "目录或名称不能为空、点号或带首尾空白"
    );
    ensure!(
        name.len() <= 240
            && !name
                .chars()
                .any(|c| c.is_control() || "/\\<>:\"|?*".contains(c)),
        "目录或名称包含不支持的字符或过长"
    );
    let stem = name.split('.').next().unwrap().to_ascii_uppercase();
    ensure!(
        ![
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"
        ]
        .contains(&stem.as_str()),
        "名称为系统保留名称"
    );
    Ok(())
}
pub fn validate_relative(path: &str) -> Result<()> {
    ensure!(!path.is_empty() && path.len() <= 1200, "存储路径为空或过长");
    for part in path.split('/') {
        component(part)?;
    }
    Ok(())
}
fn managed_root(data: &Path) -> Result<PathBuf> {
    let root = data.join("files");
    if !root.exists() {
        fs::create_dir(&root)?;
    }
    ensure!(
        !fs::symlink_metadata(&root)?.file_type().is_symlink(),
        "文件存储根目录不能是符号链接"
    );
    Ok(root)
}
fn checked_path(root: &Path, relative: &str, create_dirs: bool) -> Result<PathBuf> {
    validate_relative(relative)?;
    let mut p = root.to_owned();
    let pieces = relative.split('/').collect::<Vec<_>>();
    for (index, name) in pieces.iter().enumerate() {
        p.push(name);
        if index + 1 < pieces.len() {
            if create_dirs && !p.exists() {
                fs::create_dir(&p)?;
            }
            let info = fs::symlink_metadata(&p).context("资料目录不存在")?;
            ensure!(
                info.is_dir() && !info.file_type().is_symlink(),
                "资料目录不是普通目录"
            );
        } else if let Ok(info) = fs::symlink_metadata(&p) {
            ensure!(
                info.is_file() && !info.file_type().is_symlink(),
                "资料文件不是普通文件"
            );
        }
    }
    Ok(p)
}
pub fn upload(store: &Store, data: &Path, request: Upload, bytes: &[u8]) -> Result<FileRecord> {
    ensure!(bytes.len() <= MAX_UPLOAD, "单文件不能超过 64 MiB");
    component(&request.title)?;
    ensure!(request.title.chars().count() <= 120, "资料名称最多 120 字");
    ensure!(
        !request.filename.is_empty() && request.filename.chars().count() <= 255,
        "原文件名无效"
    );
    if !request.folder.is_empty() {
        validate_relative(&request.folder)?;
    }
    ensure!(
        store.snapshot()?.items.contains_key(&request.owner_id),
        "关联对象不存在"
    );
    ensure!(request.purpose.chars().count() <= 100, "用途最多 100 字");
    let id = uuid::Uuid::new_v4().to_string();
    let ext = request
        .filename
        .rsplit_once('.')
        .map(|(_, x)| x)
        .filter(|s| !s.is_empty() && s.len() <= 16 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("bin")
        .to_ascii_lowercase();
    let suffix = format!(".{ext}");
    let title = if request.title.to_lowercase().ends_with(&suffix) {
        request.title[..request.title.len() - suffix.len()].to_owned()
    } else {
        request.title.clone()
    };
    component(&title)?;
    let name = format!("{title}--{id}.{ext}");
    let relative = if request.folder.is_empty() {
        name
    } else {
        format!("{}/{name}", request.folder)
    };
    // Limit each component in bytes too, because common filesystems use a 255-byte limit.
    ensure!(
        relative.split('/').all(|c| c.len() <= 240),
        "中文目录或文件名过长，请缩短名称"
    );
    let root = managed_root(data)?;
    let path = checked_path(&root, &relative, true)?;
    let record = FileRecord {
        id: id.clone(),
        title,
        original_name: request.filename,
        relative_path: relative,
        size: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&path).context("无法创建资料文件")?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        #[cfg(unix)]
        {
            fs::File::open(path.parent().unwrap())?.sync_all()?;
        }
        store.register_file(
            record,
            Attachment {
                owner_id: request.owner_id,
                file_id: id,
                purpose: request.purpose,
                revision: 0,
            },
        )
    })();
    if result.is_err() {
        drop(file);
        fs::remove_file(&path).context("保存失败且清理文件失败，请检查资料目录")?;
    }
    result
}
pub fn read(store: &Store, data: &Path, id: &str) -> Result<(FileRecord, Vec<u8>)> {
    let s = store.snapshot()?;
    let record = s.files.get(id).context("文件不存在")?.clone();
    let root = data.join("files");
    let info = fs::symlink_metadata(&root).context("文件存储目录不存在")?;
    ensure!(
        info.is_dir() && !info.file_type().is_symlink(),
        "文件存储目录不是普通目录"
    );
    let path = checked_path(&root, &record.relative_path, false)?;
    let size = fs::metadata(&path).context("文件已丢失或被外部移动")?.len();
    ensure!(
        size == record.size && size <= MAX_UPLOAD as u64,
        "文件大小与记录不符，请检查外部修改"
    );
    let bytes = fs::read(path)?;
    ensure!(
        format!("{:x}", Sha256::digest(&bytes)) == record.sha256,
        "文件内容与记录不符，请检查外部修改"
    );
    ensure!(bytes.len() as u64 == record.size, "读取期间文件发生变化");
    Ok((record, bytes))
}
