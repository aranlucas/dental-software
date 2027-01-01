//! ZIP packaging for server-generated file names only.
use super::*;
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub(super) fn encode(files: impl IntoIterator<Item = (String, Vec<u8>)>) -> ApiResult<Vec<u8>> {
    let mut names = std::collections::BTreeSet::new();
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .unix_permissions(0o600);
    for (path, bytes) in files {
        if !path.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .bytes()
                    .all(|n| n.is_ascii_alphanumeric() || b"-_.".contains(&n))
        }) || !names.insert(path.to_ascii_lowercase())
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
