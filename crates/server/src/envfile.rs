//! Minimal, forgiving `.env` loader.
//!
//! `KEY=value` per line; `#` starts a comment line. Everything after the first `=`
//! is the value, so spaces are fine without quotes (`SUPER_ADMIN_NAME=Prime Admin`).
//! Matching surrounding quotes ("…" or '…') are removed. A `#` inside a value is
//! kept (passwords may contain it). Variables already set in the environment win.

use std::path::Path;

/// Loads `.env` from the current folder if it exists. Returns the number of variables set.
pub fn load(path: &Path) -> anyhow::Result<usize> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let mut n = 0;
    for (key, value) in parse(&text)? {
        if std::env::var_os(&key).is_none() {
            std::env::set_var(&key, value);
            n += 1;
        }
    }
    Ok(n)
}

fn parse(text: &str) -> anyhow::Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim().trim_start_matches('\u{feff}'); // Notepad may add a BOM
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            anyhow::bail!("line {} of .env has no '=': {raw:?}", i + 1);
        };
        let key = key.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            anyhow::bail!("line {} of .env has an invalid name: {key:?}", i + 1);
        }
        let mut value = value.trim();
        for q in ['"', '\''] {
            if value.len() >= 2 && value.starts_with(q) && value.ends_with(q) {
                value = &value[1..value.len() - 1];
                break;
            }
        }
        out.push((key.to_string(), value.to_string()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn spaces_quotes_comments() {
        let v = parse("# c\n\nA=Prime Admin\nB=\"vbpc x y\"\nC='q'\nD=PrimeProjects24 <a@b.lk>\nE=pa#ss\nF=\n").unwrap();
        let get = |k: &str| v.iter().find(|(a, _)| a == k).unwrap().1.clone();
        assert_eq!(get("A"), "Prime Admin");
        assert_eq!(get("B"), "vbpc x y");
        assert_eq!(get("C"), "q");
        assert_eq!(get("D"), "PrimeProjects24 <a@b.lk>");
        assert_eq!(get("E"), "pa#ss");
        assert_eq!(get("F"), "");
        assert!(parse("NOEQUALS\n").is_err());
    }
}
