//! Keep the individual tags in static/index.html as the manifest for the
//! desktop app and source checks. For HTTP, group only adjacent ordinary
//! tags. Deferred scripts, inline content and other attributes keep their
//! exact original positions.
use std::{env, fmt::Write, fs, path::PathBuf};

struct Resource {
    prefix: &'static str,
    suffix: &'static str,
    extension: &'static str,
    mime: &'static str,
    sep: &'static str,
}
const SCRIPT: Resource = Resource {
    prefix: "<script src=\"/",
    suffix: "\"></script>",
    extension: ".js",
    mime: "text/javascript",
    sep: "\n;\n",
};
const STYLE: Resource = Resource {
    prefix: "<link rel=\"stylesheet\" href=\"/",
    suffix: "\">",
    extension: ".css",
    mime: "text/css",
    sep: "\n",
};

impl Resource {
    fn tag<'a>(&self, s: &'a str) -> Option<(&'a str, &'a str)> {
        let tag = s.strip_prefix(self.prefix)?;
        let name = &tag[..tag.find('"')?];
        if !name.ends_with(self.extension)
            || name.starts_with('.')
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
        {
            return None;
        }
        Some((name, tag[name.len()..].strip_prefix(self.suffix)?))
    }
    fn pack(&self, mut source: &str, entries: &mut Vec<String>) -> String {
        let mut html = String::new();
        let mut serial = 0;
        while let Some(i) = source.find(self.prefix) {
            html.push_str(&source[..i]);
            source = &source[i..];
            let mut names = vec![];
            while let Some((name, next)) = self.tag(source) {
                names.push(name);
                source = next;
            }
            if names.is_empty() {
                html.push_str(self.prefix);
                source = &source[self.prefix.len()..];
                continue;
            }
            if names.len() == 1 {
                write!(html, "{}{}{}", self.prefix, names[0], self.suffix).unwrap();
                continue;
            }
            serial += 1;
            let name = format!("staff-{serial}{}", self.extension);
            write!(html, "{}{}{}", self.prefix, name, self.suffix).unwrap();
            let mut out = String::new();
            writeln!(
                out,
                "Bundle::new(\"/{name}\", {:?}, {:?}, &[",
                self.mime, self.sep
            )
            .unwrap();
            for file in names {
                writeln!(out,"({file:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/static/{file}\"))),").unwrap();
            }
            out.push_str("]),\n");
            entries.push(out);
        }
        html.push_str(source);
        html
    }
}
fn main() {
    println!("cargo:rerun-if-changed=static/index.html");
    let source = fs::read_to_string("static/index.html").expect("Read the staff page");
    let mut entries = Vec::new();
    let page = STYLE.pack(&source, &mut entries);
    let page = SCRIPT.pack(&page, &mut entries);
    let out = format!(
        "static BUNDLES:[Bundle;{}]=[\n{}];\nconst INDEX:&str={page:?};",
        entries.len(),
        entries.concat()
    );
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(dir.join("web.rs"), out).expect("Write the staff asset manifest");
}
