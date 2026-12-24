//! 从 GPUI 公布的图标目录构建完整索引。排序后分组压缩，保留运行时按名称查找。
//! @author Andersen
use flate2::{Compression, write::DeflateEncoder};
use std::{env, fmt::Write as _, fs, io::Write, path::PathBuf};

/// 按稳定顺序压缩图标并生成运行时索引。
fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(
        env::var_os("DEP_GPUI_KIT_DEFAULT_ICONS_ICONS_DIR").expect("GPUI icon directory"),
    );
    println!("cargo:rerun-if-changed={}", dir.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "svg") {
            paths.push(path);
        }
    }
    paths.sort();
    assert!(!paths.is_empty(), "GPUI icon catalog is empty");
    let mut index = String::from("static ICONS: &[Entry] = &[\n");
    /// 每个独立压缩块容纳的图标数量。
    const GROUP: usize = 32;
    let mut blocks = format!(
        "static BLOCKS: [Block; {}] = [\n",
        paths.len().div_ceil(GROUP)
    );
    for (group, files) in paths.chunks(GROUP).enumerate() {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
        let mut start = 0;
        for path in files {
            let name = format!("icons/{}", path.file_name().unwrap().to_str().unwrap());
            let data = fs::read(path)?;
            let end = start + data.len();
            writeln!(
                index,
                "Entry {{ name: {name:?}, group: {group}, range: {start}..{end} }},"
            )
            .unwrap();
            encoder.write_all(&data)?;
            start = end;
        }
        fs::write(out.join(format!("{group}.deflate")), encoder.finish()?)?;
        writeln!(blocks, "Block {{ packed: include_bytes!(\"{group}.deflate\"), size: {start}, data: OnceLock::new() }},").unwrap();
    }
    fs::write(out.join("icons.rs"), format!("{index}];\n{blocks}];\n"))
}
