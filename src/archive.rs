//! ZIP packaging for server-generated file names only.
use super::*;
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub(super) fn encode(files: impl IntoIterator<Item = (String, Vec<u8>)>) -> ApiResult<Vec<u8>> {
    package(files, false)
}
// Fixed Open Packaging Conventions names only. The general archive writer
// still forbids square brackets and dot files in supplied paths.
pub(super) fn word(types: &str, relationships: &str, document: String) -> ApiResult<Vec<u8>> {
    package(
        [
            ("[Content_Types].xml".to_owned(), types.as_bytes().to_vec()),
            ("_rels/.rels".to_owned(), relationships.as_bytes().to_vec()),
            ("word/document.xml".to_owned(), document.into_bytes()),
        ],
        true,
    )
}
fn package(files: impl IntoIterator<Item = (String, Vec<u8>)>, word: bool) -> ApiResult<Vec<u8>> {
    let mut names = std::collections::BTreeSet::new();
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .unix_permissions(0o600);
    for (path, bytes) in files {
        let package_part = word && matches!(path.as_str(), "[Content_Types].xml" | "_rels/.rels");
        if !package_part
            && !path.split('/').all(|part| {
                !part.is_empty()
                    && !part.starts_with('.')
                    && part
                        .bytes()
                        .all(|n| n.is_ascii_alphanumeric() || b"-_.".contains(&n))
            })
            || !names.insert(path.to_ascii_lowercase())
        {
            return Err(bad("Unexpected or duplicate archive name"));
        }
        zip.start_file(path, options)
            .map_err(|_| bad("Could not create an archive entry"))?;
        zip.write_all(&bytes)
            .map_err(|_| bad("Could not write an archive entry"))?;
    }
    Ok(zip
        .finish()
        .map_err(|_| bad("Could not finish the record archive"))?
        .into_inner())
}
