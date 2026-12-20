use std::io::Read;
use std::path::Path;

const GGML_MAGIC: u32 = 0x6767_6d6c;

struct Family {
    name: &'static str,
    preset: &'static str,
    audio_state: i32,
    text_layer: i32,
    vocab: i32,
}

const FAMILIES: [Family; 12] = [
    Family { name: "tiny", preset: "tiny", audio_state: 384, text_layer: 4, vocab: 51865 },
    Family { name: "tiny.en", preset: "tiny.en", audio_state: 384, text_layer: 4, vocab: 51864 },
    Family { name: "base", preset: "base", audio_state: 512, text_layer: 6, vocab: 51865 },
    Family { name: "base.en", preset: "base.en", audio_state: 512, text_layer: 6, vocab: 51864 },
    Family { name: "small", preset: "small", audio_state: 768, text_layer: 12, vocab: 51865 },
    Family { name: "small.en", preset: "small.en", audio_state: 768, text_layer: 12, vocab: 51864 },
    Family { name: "medium", preset: "medium", audio_state: 1024, text_layer: 24, vocab: 51865 },
    Family { name: "medium.en", preset: "medium.en", audio_state: 1024, text_layer: 24, vocab: 51864 },
    Family { name: "large-v1", preset: "large.v1", audio_state: 1280, text_layer: 32, vocab: 51865 },
    Family { name: "large-v2", preset: "large.v2", audio_state: 1280, text_layer: 32, vocab: 51865 },
    Family { name: "large-v3", preset: "large.v3", audio_state: 1280, text_layer: 32, vocab: 51866 },
    Family { name: "large-v3-turbo", preset: "large.v3.turbo", audio_state: 1280, text_layer: 4, vocab: 51866 },
];

pub fn model_family_name(file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    let name = stem.strip_prefix("ggml-")?;
    Some(strip_quantization(name).to_string())
}

fn strip_quantization(name: &str) -> &str {
    match name.rfind("-q") {
        Some(pos) => {
            let rest = &name[pos + 2..];
            let starts_with_digit = rest.chars().next().is_some_and(|c| c.is_ascii_digit());
            if starts_with_digit && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                &name[..pos]
            } else {
                name
            }
        }
        None => name,
    }
}

fn read_header(file: &Path) -> Option<[i32; 11]> {
    let mut bytes = [0u8; 48];
    std::fs::File::open(file).ok()?.read_exact(&mut bytes).ok()?;
    if u32::from_le_bytes(bytes[0..4].try_into().ok()?) != GGML_MAGIC {
        return None;
    }
    let mut values = [0i32; 11];
    for (i, v) in values.iter_mut().enumerate() {
        let at = 4 + i * 4;
        *v = i32::from_le_bytes(bytes[at..at + 4].try_into().ok()?);
    }
    Some(values)
}

pub fn preset_for(file: &Path) -> Option<&'static str> {
    let name = model_family_name(file)?;
    let family = FAMILIES.iter().find(|f| f.name == name)?;
    let header = read_header(file)?;
    let (vocab, audio_state, text_layer) = (header[0], header[2], header[8]);
    (vocab == family.vocab && audio_state == family.audio_state && text_layer == family.text_layer)
        .then_some(family.preset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_model(dir: &Path, file: &str, vocab: i32, audio_state: i32, text_layer: i32) -> std::path::PathBuf {
        let mut bytes = GGML_MAGIC.to_le_bytes().to_vec();
        let header = [vocab, 1500, audio_state, 20, 32, 448, audio_state, 20, text_layer, 128, 1];
        for v in header {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        bytes.extend_from_slice(&[0u8; 16]);
        let path = dir.join(file);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn matches_name_and_header() {
        let dir = tempfile::tempdir().unwrap();
        let p = write_model(dir.path(), "ggml-large-v3.bin", 51866, 1280, 32);
        assert_eq!(preset_for(&p), Some("large.v3"));
        let p = write_model(dir.path(), "ggml-large-v3-turbo.bin", 51866, 1280, 4);
        assert_eq!(preset_for(&p), Some("large.v3.turbo"));
        let p = write_model(dir.path(), "ggml-base.en.bin", 51864, 512, 6);
        assert_eq!(preset_for(&p), Some("base.en"));
    }

    #[test]
    fn quantized_names_use_same_preset() {
        let dir = tempfile::tempdir().unwrap();
        let p = write_model(dir.path(), "ggml-large-v3-turbo-q5_0.bin", 51866, 1280, 4);
        assert_eq!(preset_for(&p), Some("large.v3.turbo"));
        let p = write_model(dir.path(), "ggml-small-q8_0.bin", 51865, 768, 12);
        assert_eq!(preset_for(&p), Some("small"));
    }

    #[test]
    fn mismatched_header_or_unknown_name_gives_none() {
        let dir = tempfile::tempdir().unwrap();
        let p = write_model(dir.path(), "ggml-large-v3.bin", 51865, 1280, 32);
        assert_eq!(preset_for(&p), None);
        let p = write_model(dir.path(), "ggml-custom.bin", 51865, 768, 12);
        assert_eq!(preset_for(&p), None);
        let p = write_model(dir.path(), "model.bin", 51865, 768, 12);
        assert_eq!(preset_for(&p), None);
        let junk = dir.path().join("ggml-small.bin");
        std::fs::write(&junk, b"not a model").unwrap();
        assert_eq!(preset_for(&junk), None);
        assert_eq!(preset_for(&dir.path().join("ggml-tiny.bin")), None);
    }

    #[test]
    fn strip_quantization_only_trailing_q_suffix() {
        assert_eq!(strip_quantization("large-v3-q5_0"), "large-v3");
        assert_eq!(strip_quantization("large-v3"), "large-v3");
        assert_eq!(strip_quantization("quick"), "quick");
    }
}
