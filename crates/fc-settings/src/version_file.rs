//! `version.xml`, the document the update check downloads
//! (`UpgradeVersionDescription.cs`).

use fc_core::Version;

use crate::error::Error;
use crate::xml;

/// The newest published release.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionFile {
    /// Missing parts are zero.
    pub latest: Version,
    /// Address of the installer.
    pub url: Option<String>,
}

/// Reads a `<Version>` document.
///
/// # Errors
///
/// When the text is not a well-formed `<Version>` document or a version part is
/// not an integer.
pub fn read_version_file(xml: &str) -> Result<VersionFile, Error> {
    let document = xml::parse(xml)?;
    let root = xml::root(&document, "Version")?;

    let mut latest = None;
    let mut url = None;
    for (name, node) in xml::elements(root) {
        match name {
            "Latest" if latest.is_none() => {
                let part = |name: &'static str| {
                    xml::attribute(node, name).map_or(Ok(0), |text| xml::parse_int(name, text))
                };
                latest = Some(Version::new(part("Major")?, part("Minor")?, part("Patch")?));
            }
            "URL" if url.is_none() => url = Some(xml::element_text(node)?),
            _ => {}
        }
    }

    Ok(VersionFile {
        latest: latest.unwrap_or_default(),
        url,
    })
}
