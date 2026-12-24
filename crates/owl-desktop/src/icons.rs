//! 图标首次使用时解压所在组。返回静态切片，后续渲染无需再次解压或复制 SVG。
//! @author Andersen
use flate2::read::DeflateDecoder;
use gpui_kit::SharedString;
use std::{borrow::Cow, io::Read, ops::Range, sync::OnceLock};

/// 内嵌图标的查找记录。
struct Entry {
    /// 资源路径键。
    name: &'static str,
    /// 所属压缩块序号。
    group: usize,
    /// 解压后占用的字节区间。
    range: Range<usize>,
}
/// 可按需展开的图标分组。
struct Block {
    /// 压缩后的资源字节。
    packed: &'static [u8],
    /// 预期展开长度，单位为字节。
    size: usize,
    /// 首次访问后复用的展开结果。
    data: OnceLock<std::io::Result<Vec<u8>>>,
}

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// 只解压目标路径所在的分组。
pub(super) fn load(path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
    if path.is_empty() {
        return Ok(None);
    }
    let index = ICONS
        .binary_search_by(|icon| icon.name.cmp(path))
        .map_err(|_| anyhow::anyhow!("could not find asset at path \"{path}\""))?;
    let icon = &ICONS[index];
    let block = &BLOCKS[icon.group];
    let data = block
        .data
        .get_or_init(|| {
            let mut bytes = Vec::with_capacity(block.size);
            DeflateDecoder::new(block.packed).read_to_end(&mut bytes)?;
            Ok(bytes)
        })
        .as_ref()
        .map_err(|err| anyhow::anyhow!("图标解压失败 {err}"))?;
    let svg = data
        .get(icon.range.clone())
        .ok_or_else(|| anyhow::anyhow!("图标数据不完整"))?;
    Ok(Some(Cow::Borrowed(svg)))
}

/// 按资源前缀列举图标。
pub(super) fn list(prefix: &str) -> Vec<SharedString> {
    ICONS
        .iter()
        .filter(|icon| icon.name.starts_with(prefix))
        .map(|icon| icon.name.into())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AssetSource, assets::AllAssets};

    /// 验证索引覆盖上游完整图标集。
    #[test]
    fn catalog_matches_complete_gpui_assets() {
        assert!(load("").unwrap().is_none());
        assert!(load("icons/missing-test-icon.svg").is_err());
        for prefix in ["", "icons/", "icons/mail", "unknown/"] {
            let mut original = AllAssets.list(prefix).unwrap();
            original.sort_unstable();
            assert_eq!(list(prefix), original);
        }
        for icon in ICONS {
            let bytes = load(icon.name).unwrap().unwrap();
            assert_eq!(
                bytes,
                AllAssets.load(icon.name).unwrap().unwrap(),
                "{}",
                icon.name
            );
            assert_eq!(bytes.as_ptr(), load(icon.name).unwrap().unwrap().as_ptr());
        }
    }
}
