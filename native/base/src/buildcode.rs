//! Path of Building codes: base64 (URL-safe) of zlib-compressed XML with a <PathOfBuilding2> root.
use base64::{alphabet::URL_SAFE, engine::general_purpose::GeneralPurpose, engine::DecodePaddingMode, engine::GeneralPurposeConfig, Engine};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use std::io::{Read, Write};

/// Upper bound for a pasted or downloaded code (real codes are 5–40 KB).
pub const MAX_CODE_LENGTH: usize = 500_000;
const MAX_XML: u64 = 20_000_000;

const B64: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true),
);

/// Removes spaces and line breaks. None if the text cannot be a build code.
pub fn normalize_build_code(text: &str) -> Option<String> {
    if text.len() > MAX_CODE_LENGTH * 2 {
        return None;
    }
    let code: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let fine = (100..=MAX_CODE_LENGTH).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=_-".contains(&b));
    fine.then_some(code)
}

/// Does the XML have an element with this name?
pub fn has_root(xml: &str, tag: &str) -> bool {
    let open = format!("<{tag}");
    xml.match_indices(&open).any(|(i, m)| xml[i + m.len()..].starts_with(|c: char| c == '>' || c.is_whitespace()))
}

pub fn decode_build_code(code: &str) -> Result<String, String> {
    const NOT: &str = "This is not a Path of Building code.";
    let b64 = code.trim().replace('+', "-").replace('/', "_");
    let packed = B64.decode(b64).map_err(|_| NOT)?;
    let mut raw = Vec::new();
    ZlibDecoder::new(&packed[..]).take(MAX_XML + 1).read_to_end(&mut raw).map_err(|_| NOT)?;
    if raw.len() as u64 > MAX_XML {
        return Err(NOT.into());
    }
    let xml = String::from_utf8_lossy(&raw).into_owned();
    if has_root(&xml, "PathOfBuilding2") {
        Ok(xml)
    } else if has_root(&xml, "PathOfBuilding") {
        Err("This is a Path of Exile 1 build code. Use a code from Path of Building for PoE2.".into())
    } else {
        Err(NOT.into())
    }
}

pub fn encode_build_code(xml: &str) -> String {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
    z.write_all(xml.as_bytes()).and_then(|_| z.finish()).map(|v| B64.encode(v)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    const CODE: &str = include_str!("../../../test/fixtures/deadeye.code");

    #[test]
    fn reads_a_real_code_and_writes_it_back() {
        let code = normalize_build_code(CODE).unwrap();
        let xml = decode_build_code(&code).unwrap();
        assert!(xml.contains("<PathOfBuilding2"));
        assert_eq!(decode_build_code(&encode_build_code(&xml)).unwrap(), xml);
        let broken = format!(" {}\r\n{} ", &code[..50], &code[50..]);
        assert_eq!(normalize_build_code(&broken).unwrap(), code);
    }

    #[test]
    fn refuses_other_text() {
        assert_eq!(normalize_build_code("hello"), None);
        assert_eq!(normalize_build_code(&"ä".repeat(200)), None);
        assert_eq!(normalize_build_code(&"A".repeat(MAX_CODE_LENGTH + 1)), None);
        assert!(decode_build_code(&"A".repeat(200)).unwrap_err().contains("not a Path of Building code"));
        let poe1 = encode_build_code("<PathOfBuilding>\n</PathOfBuilding>");
        assert!(decode_build_code(&poe1).unwrap_err().contains("Path of Exile 1"));
    }
}
