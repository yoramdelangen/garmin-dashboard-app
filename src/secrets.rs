//! Owner-only secret storage on disk (dir 0700, files 0600). Secrets are never echoed back or logged.
use anyhow::{bail, Result};
use std::{fs, io::Write, path::Path};

pub fn check_name(name: &str) -> Result<()> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        bail!("invalid secret name");
    }
    Ok(())
}

/// Trim and validate a secret value (no empty, no newlines, bounded length).
pub fn check_value(value: &str) -> Result<&str> {
    let value = value.trim();
    if value.is_empty() || value.len() > 1024 || value.contains(['\n', '\r']) {
        bail!("invalid value");
    }
    Ok(value)
}

pub fn write(dir: &Path, name: &str, value: &str) -> Result<()> {
    check_name(name)?;
    let value = check_value(value)?;
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    let path = dir.join(name);
    let tmp = dir.join(format!(".{name}.tmp"));
    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(value.as_bytes())?;
        f.sync_all()?;
    }
    fs::rename(tmp, path)?; // atomic replace
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writes_owner_only_and_rejects_bad_input() {
        let d = std::env::temp_dir().join(format!("gc-sec-{}", std::process::id()));
        write(&d, "garmin_personal_api_key", "  abc123 \n").unwrap();
        assert_eq!(fs::read_to_string(d.join("garmin_personal_api_key")).unwrap(), "abc123");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(d.join("garmin_personal_api_key")).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert!(write(&d, "../evil", "x").is_err());
        assert!(write(&d, "ok", "").is_err());
        assert!(write(&d, "ok", "a\nb").is_err());
        fs::remove_dir_all(d).ok();
    }
}
