use std::path::Path;

pub const GIB: f64 = 1_073_741_824.0;

pub fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.2} GiB", bytes as f64 / GIB)
    } else if bytes >= 1024 * 1024 {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.2} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}

pub fn json_escape(input: &str) -> String {
    let mut out = String::new();
    for c in input.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c <= '\u{001f}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

// Snapshot fields encode the separators and '%' without dependencies.
// This is an interchange format for UTF-8 path renderings, not a byte-perfect
// representation of paths containing invalid UTF-8 on Unix.
pub fn escape_field(input: &str) -> String {
    let mut out = String::new();
    for c in input.chars() {
        match c {
            '%' => out.push_str("%25"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            '\t' => out.push_str("%09"),
            _ => out.push(c),
        }
    }
    out
}

pub fn unescape_field(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() { return Err("Truncated percent escape".into()); }
            let digits = std::str::from_utf8(&bytes[i+1..i+3]).map_err(|_| "Bad escape bytes")?;
            let number = u8::from_str_radix(digits, 16).map_err(|_| "Invalid percent escape")?;
            out.push(number);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "Invalid UTF-8 snapshot field".into())
}

pub fn extension(path: &Path) -> String {
    path.extension()
        .map(|x| format!(".{}", x.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_else(|| "(none)".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escapers_roundtrip_unicode_and_delimiters() {
        let s = "κώδικας/%\t\n\r.txt";
        assert_eq!(unescape_field(&escape_field(s)).unwrap(), s);
    }
    #[test]
    fn json_is_valid_escaped_segment() {
        assert_eq!(json_escape("a\"b\n"), "a\\\"b\\n");
    }
}
