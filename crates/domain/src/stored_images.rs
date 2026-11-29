//! Enterprise > Stored Images:
//! pictures the workspace keeps, with the standard columns Thumbnail, Default, Name, Purpose and Description, and its Add (an
//! image file of the kinds the standard Open dialog lists), Delete and Save (the image back to a file). The workspace stores
//! them as one revisioned list (sam_storage); the bytes are kept as base64 text.
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The standard Open dialog filter for Add: All (*.gif;*.jpg;*.jpeg;*.png;*.bmp;*.tif;*.tiff;*.ico).
pub const EXTENSIONS: [&str; 8] = ["gif", "jpg", "jpeg", "png", "bmp", "tif", "tiff", "ico"];
pub const MAX_IMAGES: usize = 100;
/// The largest image one entry holds; all of them together stay under the workspace's 16 MiB record.
pub const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_NAME_CHARS: usize = 100;
pub const MAX_TEXT_CHARS: usize = 255;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StoredImage {
    pub name: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub description: String,
    /// The standard Default tick: at most one image is the default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default: bool,
    /// The file it was added from (its extension is the image's kind).
    pub file_name: String,
    /// The image bytes, base64.
    pub data: String,
}

/// The workspace's stored images: the revision a change must name, and the list in its order.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Images {
    #[serde(default)]
    pub revision: i64,
    #[serde(default)]
    pub images: Vec<StoredImage>,
}

fn extension(file_name: &str) -> Option<String> {
    let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let (_, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

fn text(value: &str, max: usize, what: &str) -> Result<(), String> {
    if value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(format!("{what} is at most {max} characters, with no control characters."));
    }
    Ok(())
}

impl StoredImage {
    /// A new entry from an image file: its name is the file's name without the folder and extension.
    pub fn from_file(file_name: &str, bytes: &[u8]) -> Result<Self, String> {
        let plain = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name).to_owned();
        if extension(&plain).is_none() {
            return Err(format!("{plain} is not one of the image files Stored Images takes: {}.", EXTENSIONS.join(", ")));
        }
        if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!("{plain} is {} bytes; an image is 1 byte to {} MiB.", bytes.len(), MAX_IMAGE_BYTES / (1024 * 1024)));
        }
        let name = plain.rsplit_once('.').map_or(plain.as_str(), |(stem, _)| stem).chars().take(MAX_NAME_CHARS).collect();
        Ok(Self {
            name,
            purpose: String::new(),
            description: String::new(),
            default: false,
            file_name: plain,
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        })
    }
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        base64::engine::general_purpose::STANDARD.decode(&self.data).map_err(|_| format!("The stored image {} is damaged.", self.name))
    }
    /// The image's kind as the standard filter names it (PNG, JPG...).
    pub fn kind(&self) -> String {
        extension(&self.file_name).unwrap_or_default().to_ascii_uppercase()
    }
}

impl Images {
    pub fn validate(&self) -> Result<(), String> {
        if self.images.len() > MAX_IMAGES {
            return Err(format!("Stored Images holds at most {MAX_IMAGES} images."));
        }
        let mut names = BTreeSet::new();
        let mut total = 0usize;
        for image in &self.images {
            let name = image.name.trim();
            if name.is_empty() || name != image.name {
                return Err("Every stored image has a name, with no leading or trailing space.".into());
            }
            text(&image.name, MAX_NAME_CHARS, "An image name")?;
            text(&image.purpose, MAX_TEXT_CHARS, "A purpose")?;
            text(&image.description, MAX_TEXT_CHARS, "A description")?;
            if !names.insert(image.name.to_lowercase()) {
                return Err(format!("The image name {} is used twice (letter case does not distinguish names).", image.name));
            }
            if extension(&image.file_name).is_none() {
                return Err(format!("The stored image {} is not one of {}.", image.name, EXTENSIONS.join(", ")));
            }
            let size = image.bytes()?.len();
            if size == 0 || size > MAX_IMAGE_BYTES {
                return Err(format!("The stored image {} is {size} bytes; an image is 1 byte to {} MiB.", image.name, MAX_IMAGE_BYTES / (1024 * 1024)));
            }
            total += size;
        }
        if total > MAX_TOTAL_BYTES {
            return Err(format!("Stored images hold at most {} MiB together.", MAX_TOTAL_BYTES / (1024 * 1024)));
        }
        if self.images.iter().filter(|i| i.default).count() > 1 {
            return Err("Only one stored image is the default.".into());
        }
        Ok(())
    }

    /// Add: the image from a file, named after it (a name already in the list gets " (2)", " (3)"...). Returns its place.
    pub fn add(&mut self, file_name: &str, bytes: &[u8]) -> Result<usize, String> {
        if self.images.len() >= MAX_IMAGES {
            return Err(format!("Stored Images holds at most {MAX_IMAGES} images."));
        }
        let mut image = StoredImage::from_file(file_name, bytes)?;
        let taken = |n: &str| self.images.iter().any(|i| i.name.eq_ignore_ascii_case(n));
        if taken(&image.name) {
            let base = image.name.clone();
            image.name = (2..).map(|n| format!("{base} ({n})")).find(|n| !taken(n)).unwrap_or(base);
        }
        self.images.push(image);
        Ok(self.images.len() - 1)
    }

    /// The standard Default tick: this image becomes the default and no other is.
    pub fn set_default(&mut self, index: usize, on: bool) {
        for (i, image) in self.images.iter_mut().enumerate() {
            image.default = on && i == index;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_names_the_image_after_its_file_and_keeps_names_apart() {
        let mut images = Images::default();
        assert_eq!(images.add(r"C:\Logos\Company Logo.PNG", b"png-bytes").unwrap(), 0);
        assert_eq!(images.add("company logo.jpg", b"jpg-bytes").unwrap(), 1);
        assert_eq!(images.images[0].name, "Company Logo");
        assert_eq!(images.images[1].name, "company logo (2)");
        assert_eq!(images.images[0].kind(), "PNG");
        assert_eq!(images.images[1].bytes().unwrap(), b"jpg-bytes");
        images.validate().unwrap();
        assert!(images.add("notes.txt", b"x").unwrap_err().contains("gif, jpg, jpeg, png, bmp, tif, tiff, ico"));
        assert!(images.add("empty.png", b"").is_err());
    }

    #[test]
    fn one_default_and_bad_lists_are_refused_in_words() {
        let mut images = Images::default();
        images.add("a.png", b"a").unwrap();
        images.add("b.gif", b"b").unwrap();
        images.set_default(1, true);
        assert_eq!(images.images.iter().map(|i| i.default).collect::<Vec<_>>(), [false, true]);
        images.set_default(0, true);
        assert_eq!(images.images.iter().map(|i| i.default).collect::<Vec<_>>(), [true, false]);
        images.validate().unwrap();
        let mut two = images.clone();
        two.images[1].default = true;
        assert!(two.validate().unwrap_err().contains("one stored image is the default"));
        let mut same = images.clone();
        same.images[1].name = "A".into();
        assert!(same.validate().unwrap_err().contains("used twice"));
        let mut blank = images.clone();
        blank.images[0].name = " a".into();
        assert!(blank.validate().is_err());
        let mut damaged = images;
        damaged.images[0].data = "%%%".into();
        assert!(damaged.validate().unwrap_err().contains("damaged"));
    }
}
