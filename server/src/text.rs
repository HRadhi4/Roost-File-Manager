//! Reading and writing text the way it was saved. Notepad and Excel often don't use UTF-8
//! (Arabic CSV files, "Unicode text"), so the file's own way is worked out when it opens and
//! kept when it is saved.
use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8};

pub struct Text {
    /// Always with plain line ends and without the invisible mark some programs put first.
    pub content: String,
    encoding: &'static Encoding,
    bom: bool,
    crlf: bool,
}

/// None when it isn't text at all.
pub fn decode(bytes: &[u8]) -> Option<Text> {
    let (encoding, skip) = match Encoding::for_bom(bytes) {
        Some((e, n)) => (e, n),
        None => {
            if bytes.iter().take(8000).any(|b| *b == 0) {
                return None;
            }
            if std::str::from_utf8(bytes).is_ok() {
                (UTF_8, 0)
            } else {
                // Real text has no control characters apart from tabs, line ends and the like.
                let head = &bytes[..bytes.len().min(8000)];
                let odd = head.iter().filter(|b| **b < 32 && !matches!(**b, b'\t' | b'\n' | b'\r' | 12 | 27)).count();
                if odd * 100 > head.len() {
                    return None;
                }
                let mut d = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
                d.feed(bytes, true);
                (d.guess(None, chardetng::Utf8Detection::Deny), 0)
            }
        }
    };
    let (text, _) = encoding.decode_without_bom_handling(&bytes[skip..]);
    let crlf = text.find('\n').is_some_and(|i| i > 0 && text.as_bytes()[i - 1] == b'\r');
    let content = if crlf { text.replace("\r\n", "\n") } else { text.into_owned() };
    Some(Text { content, encoding, bom: skip > 0, crlf })
}

/// Shortens the first part of a big file to its last whole line (or letter), so nothing is cut in half.
pub fn end_on_a_line(bytes: &mut Vec<u8>) {
    if let Some(i) = bytes.iter().rposition(|b| *b == b'\n') {
        bytes.truncate(i + 1);
        if bytes.starts_with(&[0xFF, 0xFE]) {
            bytes.push(0); // the other half of the line end in UTF-16
        }
    } else if let Err(e) = std::str::from_utf8(bytes) {
        if e.error_len().is_none() {
            bytes.truncate(e.valid_up_to());
        }
    }
}

/// The new text, written the way the old file was. Letters the old way can't hold make it UTF-8,
/// so nothing typed is ever lost.
pub fn encode(content: &str, old: Option<&[u8]>) -> Vec<u8> {
    let Some(old) = old.and_then(decode) else { return content.as_bytes().to_vec() };
    let content = if old.crlf && !content.contains("\r\n") { content.replace('\n', "\r\n") } else { content.to_string() };
    if old.encoding == UTF_16LE || old.encoding == UTF_16BE {
        let le = old.encoding == UTF_16LE;
        return std::iter::once(0xFEFFu16).chain(content.encode_utf16()).flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() }).collect();
    }
    let (bytes, used, lost) = old.encoding.encode(&content);
    let mut out = if old.bom && used == UTF_8 { vec![0xEF, 0xBB, 0xBF] } else { vec![] };
    if lost { out.extend_from_slice(content.as_bytes()) } else { out.extend_from_slice(&bytes) }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(bytes: &[u8], reads: &str) {
        let t = decode(bytes).expect("is text");
        assert_eq!(t.content, reads);
        assert_eq!(encode(&t.content, Some(bytes)), bytes, "saving without changes leaves the file as it was");
    }

    #[test]
    fn opens_and_keeps_every_way_of_saving_text() {
        same(b"a,b\n1,2\n", "a,b\n1,2\n");
        same("سلام\r\nx\r\n".as_bytes(), "سلام\nx\n");
        same("\u{feff}name\r\n".as_bytes(), "name\n");
        let arabic = "الاسم,العمر\r\nعلي حسن,35\r\nفاطمة أحمد,29\r\n";
        same(&encoding_rs::WINDOWS_1256.encode(arabic).0, &arabic.replace("\r\n", "\n"));
        same(&encoding_rs::WINDOWS_1252.encode("un café crème, s’il vous plaît\n").0, "un café crème, s’il vous plaît\n");
        let le: Vec<u8> = "\u{feff}hi مرحبا\r\n".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        same(&le, "hi مرحبا\n");
        let be: Vec<u8> = "\u{feff}hi\n".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        same(&be, "hi\n");
        same(b"", "");
    }

    #[test]
    fn never_loses_letters_and_refuses_what_is_not_text() {
        let old = encoding_rs::WINDOWS_1252.encode("un café crème, s’il vous plaît\n").0.into_owned();
        assert_eq!(encode("café 中文\n", Some(&old)), "café 中文\n".as_bytes());
        let mut cut = "a\nسلام".as_bytes()[..5].to_vec();
        end_on_a_line(&mut cut);
        assert_eq!(cut, b"a\n");
        let mut cut = "سلام".as_bytes()[..5].to_vec();
        end_on_a_line(&mut cut);
        assert_eq!(cut, "سل".as_bytes());
        assert!(decode(b"\x7fELF\x02\x00\x00\x00").is_none());
        assert!(decode(&(0..=255u8).filter(|b| *b != 0).cycle().take(4000).collect::<Vec<_>>()).is_none());
    }
}
