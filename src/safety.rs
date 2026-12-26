//! Guard rails against deleting things that would break the system.
//!
//! Three verdicts:
//! * `Forbidden` – never deleted, whatever the user says.
//! * `Caution`   – allowed only after an explicit extra confirmation.
//! * `Ok`.

use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Caution(String),
    Forbidden(String),
}

impl Verdict {
    pub fn is_forbidden(&self) -> bool {
        matches!(self, Verdict::Forbidden(_))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Os {
    Mac,
    Linux,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

pub const PRIVATE: &str = "Credential stores and browser profiles are excluded from content comparisons and cleanup.";

/// Check complete components, including those above a directly selected root.
/// Metadata-only disk usage scans deliberately do not apply this filter.
pub fn private_path(path: &Path) -> bool {
    path.ancestors().any(|p| {
        let Some(name) = p.file_name() else { return false };
        let Some(name) = name.to_str() else { return true };
        private_entry(p.parent().unwrap_or(Path::new("")), name)
    })
}

/// Called for individual entries when the parent has already passed private_path.
pub fn private_entry(parent: &Path, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let name = lower.as_str();
    if matches!(
        name,
        ".ssh"
            | ".gnupg"
            | ".aws"
            | ".kube"
            | ".docker"
            | ".password-store"
            | "keychains"
            | ".azure"
            | ".git-credentials"
            | ".netrc"
            | ".npmrc"
            | ".env"
            | "id_rsa"
            | "id_dsa"
            | "id_ecdsa"
            | "id_ed25519"
            | ".mozilla"
            | ".pki"
            | ".1password"
            | ".secrets"
            | ".op"
            | ".vault-token"
            | ".authinfo"
            | "id_ed25519_sk"
            | "id_ecdsa_sk"
            | "logins.json"
            | "logins-backup.json"
            | "cookies.binarycookies"
            | "cookies.txt"
            | "cookies.json"
            | "sessionstore.jsonlz4"
            | "sessionstore-backups"
            | "local state"
    ) || name.starts_with(".env.")
        || name.ends_with(".keychain-db")
        || name.ends_with(".keychain")
    {
        return true;
    }

    // SQLite can hold recently written credentials in a journal or WAL.
    let database = ["-wal", "-shm", "-journal"].iter().find_map(|suffix| name.strip_suffix(suffix)).unwrap_or(name);
    if matches!(
        database,
        "login data"
            | "login data for account"
            | "cookies"
            | "cookies.sqlite"
            | "web data"
            | "key3.db"
            | "key4.db"
            | "signons.sqlite"
            | "cert9.db"
            | "permissions.sqlite"
    ) {
        return true;
    }

    let parent_is = |expected: &str| parent.file_name().is_some_and(|part| part.eq_ignore_ascii_case(expected));
    match name {
        "chrome"
        | "chrome beta"
        | "chrome canary"
        | "brave-browser-beta"
        | "google chrome canary"
        | "firefox developer edition"
        | "firefox nightly"
        | "thunderbird"
        | "chrome dev"
        | "google chrome"
        | "google-chrome"
        | "chromium"
        | "firefox"
        | "waterfox"
        | "librewolf"
        | "bravesoftware"
        | "brave-browser"
        | "microsoft edge"
        | "microsoft edge beta"
        | "microsoft edge dev"
        | "microsoft edge canary"
        | "vivaldi"
        | "arc"
        | "com.operasoftware.opera"
        | "zen"
        | "orion" => parent_is("Application Support") || parent_is("Google") || parent_is(".config"),
        "safari" | "safari technology preview" | "webkit" | "safarisandboxbroker" => parent_is("Library"),
        "com.apple.safari" | "com.apple.safaritechnologypreview" => parent_is("Containers"),
        "group.com.apple.safari" => parent_is("Group Containers"),
        "gcloud" | "gh" | "op" => parent_is(".config"),
        "credentials.toml" | "credentials" => parent_is(".cargo"),
        "user data" => ["Chrome", "Chromium", "Edge", "Brave-Browser"].iter().any(|p| parent_is(p)),
        _ => false,
    }
}

/// Normalize absolute paths before matching the macOS cleanup rules.
fn norm(p: &str, os: Os) -> String {
    let mut s = p.replace('\\', "/");
    if os == Os::Mac {
        s = s.to_lowercase();
    }
    let prefix = if s.starts_with('/') { "/" } else { "" };
    let mut parts = Vec::new();
    for seg in s.split('/') {
        match seg {
            "" | "." => {}
            ".." if !parts.is_empty() && parts.last() != Some(&"..") => {
                parts.pop();
            }
            ".." if !prefix.is_empty() => {}
            _ => parts.push(seg),
        }
    }
    format!("{prefix}{}", parts.join("/"))
}

fn is_under(path: &str, base: &str) -> bool {
    path == base || (path.starts_with(base) && (base.ends_with('/') || path[base.len()..].starts_with('/')))
}

/// `path` is `base` itself or one of its ancestors.
fn contains(path: &str, base: &str) -> bool {
    is_under(base, path)
}

pub struct Rules {
    /// Deleting these, anything inside them, or any ancestor is forbidden.
    forbidden_trees: Vec<String>,
    /// Deleting these or an ancestor is forbidden; their *content* is fine (with caution).
    forbidden_exact: Vec<String>,
    /// Content of these requires caution.
    caution_trees: Vec<String>,
    os: Os,
}

impl Rules {
    pub fn for_os(os: Os, home: Option<&str>) -> Rules {
        let h = home.map(|h| norm(h, os));
        let mut r = Rules { forbidden_trees: vec![], forbidden_exact: vec![], caution_trees: vec![], os };
        let t = |v: &mut Vec<String>, items: &[&str]| v.extend(items.iter().map(|s| norm(s, os)));
        // a folder in the home folder, normalised like the paths it is compared with
        let under = |sub: &str| norm(&format!("{}/{sub}", h.as_deref().unwrap_or_default()), os);
        t(
            &mut r.forbidden_trees,
            &[
                "/System",
                "/bin",
                "/sbin",
                "/etc",
                "/boot",
                "/dev",
                "/proc",
                "/sys",
                "/lib",
                "/lib32",
                "/lib64",
                "/libx32",
                "/private/etc",
                "/private/var/db",
                "/private/var/vm",
                "/private/var/root",
                "/usr/bin",
                "/usr/sbin",
                "/usr/lib",
                "/usr/libexec",
                "/usr/share",
                "/usr/include",
                "/Library/Apple",
                "/var/lib",
                "/var/db",
                "/var/vm",
                "/run",
                "/srv",
                "/root",
                "/efi",
                "/Library/Keychains",
                "/Library/Preferences/SystemConfiguration",
            ],
        );
        t(
            &mut r.forbidden_exact,
            &[
                "/",
                "/usr",
                "/usr/local",
                "/var",
                "/private",
                "/private/var",
                "/private/tmp",
                "/tmp",
                "/Applications",
                "/Library",
                "/Users",
                "/home",
                "/opt",
                "/Volumes",
                "/mnt",
                "/media",
                "/cores",
                "/snap",
                "/var/log",
                "/var/cache",
                "/nix",
            ],
        );
        t(&mut r.caution_trees, &["/Applications", "/Library", "/usr/local", "/opt", "/var", "/private", "/snap", "/nix"]);
        if let Some(h) = &h {
            r.forbidden_exact.push(h.clone());
            for sub in ["Library", "Documents", "Desktop", "Pictures", "Music", "Movies", "Downloads", ".config", ".local", "Applications"] {
                r.forbidden_exact.push(under(sub));
            }
            // Credential paths are protected at any depth by private_path.
            r.forbidden_trees.push(under("Library/Mobile Documents"));
            for sub in ["Library", ".config", ".local/share"] {
                r.caution_trees.push(under(sub));
            }
        }
        r
    }

    pub fn current() -> Rules {
        let home = crate::settings::home_dir().map(|h| h.to_string_lossy().into_owned());
        let mut r = Rules::for_os(Os::current(), home.as_deref());
        // Never delete ourselves.
        if let Ok(exe) = std::env::current_exe() {
            r.forbidden_trees.push(norm(&exe.to_string_lossy(), r.os));
        }
        r
    }

    pub fn check(&self, path: &str) -> Verdict {
        let p = norm(path, self.os);
        if p.is_empty() {
            return Verdict::Forbidden("empty path".into());
        }
        if private_path(Path::new(path)) || private_path(Path::new(&p)) {
            return Verdict::Forbidden(PRIVATE.into());
        }
        let depth = p.trim_matches('/').split('/').filter(|s| !s.is_empty()).count();
        if depth == 0 {
            return Verdict::Forbidden("this is the root of a disk".into());
        }
        if (p.to_ascii_lowercase().starts_with("/volumes/") && depth == 2)
            || (p.starts_with("/mnt/") && depth == 2)
            || (p.starts_with("/media/") && depth <= 3)
        {
            return Verdict::Forbidden("this is a mounted volume".into());
        }
        for f in &self.forbidden_trees {
            if is_under(&p, f) || contains(&p, f) {
                return Verdict::Forbidden(format!("protected system location ({f})"));
            }
        }
        for f in &self.forbidden_exact {
            if contains(&p, f) {
                return Verdict::Forbidden(format!("essential folder ({f})"));
            }
        }
        for c in &self.caution_trees {
            if is_under(&p, c) {
                return Verdict::Caution(format!("inside {c}: apps or system components may stop working"));
            }
        }
        let name = p.rsplit('/').next().unwrap_or("");
        if name.starts_with('.') && depth <= 3 {
            return Verdict::Caution("hidden configuration folder".into());
        }
        Verdict::Ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_path_boundaries() {
        for name in [
            ".config/gcloud/access_tokens.db",
            ".kube/config",
            ".password-store/item",
            "Library/Keychains/login.keychain-db",
            "Library/Containers/com.apple.Safari/Data/item",
            "Library/Application Support/BraveSoftware/Brave-Browser/Default/item",
            "Library/Application Support/Microsoft Edge/Profile 2/item",
            "Library/Application Support/Firefox/Profiles/test/item",
            "Network/Cookies-journal",
            "Cookies.sqlite-wal",
            "Cookies.binarycookies",
            "login data for account-shm",
            "local state",
            "LOGINS.JSON",
            "Key4.db",
            ".env.production",
            "id_ed25519",
        ] {
            assert!(private_path(&Path::new("/Users/example").join(name)), "{name}");
        }
        for path in ["/Users/example/.ssh-backups/a", "/Users/example/Recipes/Cookies.png", "/Projects/Chrome/readme.md", "/Data/key4.db.txt"] {
            assert!(!private_path(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn unix_rules() {
        let r = Rules::for_os(Os::Mac, Some("/Users/me"));
        assert!(r.check("/").is_forbidden());
        assert!(r.check("/System/Library/x").is_forbidden());
        assert!(r.check("/Users").is_forbidden());
        assert!(r.check("/Users/me").is_forbidden());
        assert!(r.check("/Users/me/").is_forbidden());
        assert!(r.check("/Users/me/.ssh/id_rsa").is_forbidden());
        assert!(r.check("/private").is_forbidden()); // ancestor of /private/etc
        assert!(r.check("/Volumes/Backup").is_forbidden());
        assert!(r.check("/usr").is_forbidden());
        assert!(matches!(r.check("/Applications/Foo.app"), Verdict::Caution(_)));
        assert!(matches!(r.check("/Users/me/Library/Caches/foo"), Verdict::Caution(_)));
        assert_eq!(r.check("/Users/me/Downloads/big.iso"), Verdict::Ok);
        assert_eq!(r.check("/Users/me/projects/node_modules"), Verdict::Ok);
        assert_eq!(r.check("/Users/me/Downloads/big.iso"), Verdict::Ok);
        assert!(r.check("/Users/me/Downloads").is_forbidden());
    }

    #[test]
    fn unix_spellings() {
        let r = Rules::for_os(Os::Linux, Some("/home/me/"));
        assert!(r.check("/home/me/Documents").is_forbidden());
        assert!(r.check("/tmp/../etc/passwd").is_forbidden());
        assert!(r.check("//usr//bin/./ls").is_forbidden());
        assert!(r.check("/home/me/x/../.ssh/id_ed25519").is_forbidden());
        assert!(r.check("/../..").is_forbidden());
        assert_eq!(r.check("/home/me/Videos/../Downloads/big.iso"), Verdict::Ok);
        assert_eq!(norm("a/../../b", Os::Linux), "../b");
    }
}
