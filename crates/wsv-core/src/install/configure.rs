//! Config text transformations used when a version is activated, ported from
//! the regexes in `src/commands/stack/install.js`. They work line by line;
//! every `^...$` pattern there is line-anchored, so the results match.

/// Suffix wsv appends to extension lines it comments out.
pub const WSV_DISABLED_MARK: &str = "; disabled by wsv:";

fn ws_len(s: &str) -> usize {
    s.len() - s.trim_start_matches([' ', '\t']).len()
}

fn trim_ws(s: &str) -> &str {
    s.trim_start_matches([' ', '\t'])
}

/// Lines as (body, line break) pairs; the break is "", "\n" or "\r\n".
fn lines(content: &str) -> impl Iterator<Item = (&str, &str)> {
    content.split_inclusive('\n').map(|line| {
        if let Some(body) = line.strip_suffix("\r\n") {
            (body, "\r\n")
        } else if let Some(body) = line.strip_suffix('\n') {
            (body, "\n")
        } else {
            (line, "")
        }
    })
}

fn eol_of(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// `"?value"?` at the start of `s` (as `"?([^"\r\n;]+?)"?` would match it
/// when followed by optional blanks). Returns (matched length, value).
fn quoted_value(s: &str) -> Option<(usize, &str)> {
    let start = usize::from(s.starts_with('"'));
    let seg_len = s[start..].find(['"', ';']).unwrap_or(s.len() - start);
    let seg = &s[start..start + seg_len];
    if s[start + seg_len..].starts_with('"') {
        (!seg.is_empty()).then_some((start + seg_len + 1, seg))
    } else {
        let value = seg.trim_end_matches([' ', '\t']);
        (!value.is_empty()).then_some((start + value.len(), value))
    }
}

/// `(zend_)?extension<blanks>=<blanks>"?value"?` at the start of `s`.
/// Returns (directive length, value).
fn ext_directive(s: &str) -> Option<(usize, &str)> {
    let after = s
        .strip_prefix("zend_")
        .unwrap_or(s)
        .strip_prefix("extension")?;
    let mut i = s.len() - after.len();
    i += ws_len(&s[i..]);
    if !s[i..].starts_with('=') {
        return None;
    }
    i += 1;
    i += ws_len(&s[i..]);
    let (len, value) = quoted_value(&s[i..])?;
    Some((i + len, value))
}

/// The extension name in an `extension=` value: "php_gd.dll" → "gd".
pub fn extension_name(value: &str) -> &str {
    let file = value.trim().rsplit(['/', '\\']).next().unwrap_or_default();
    let name = file.strip_prefix("php_").unwrap_or(file);
    match name.len().checked_sub(4) {
        Some(i) if name.is_char_boundary(i) && name[i..].eq_ignore_ascii_case(".dll") => &name[..i],
        _ => name,
    }
}

/// What `reconcile_php_ini` needs to know about the PHP being activated.
pub struct PhpTarget<'a> {
    pub version: &'a str,
    /// Whether an `extension=` value can be loaded (its DLL exists).
    pub available: &'a dyn Fn(&str) -> bool,
    /// `ext/php_opcache.dll` exists (PHP < 8.5 ships OPcache as a DLL).
    pub opcache_dll: bool,
    /// For an absolute `extension_dir` value: the replacement and a note,
    /// when it names another version's folder.
    pub retarget_ext_dir: &'a dyn Fn(&str) -> Option<(String, String)>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PhpIniChanges {
    pub content: String,
    pub disabled: Vec<String>,
    pub enabled: Vec<String>,
    pub notes: Vec<String>,
}

/// Whether PHP has OPcache built in (8.5 and later).
pub fn opcache_built_in(version: &str) -> bool {
    let mut parts = version.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    major > 8 || (major == 8 && minor >= 5)
}

/// Make a php.ini carried over from another PHP version load cleanly, in
/// both directions, so switching back and forth keeps the same extensions:
/// - comment out extensions this version can't load (and the OPcache
///   `zend_extension` on PHP >= 8.5, where it's built in)
/// - re-enable lines wsv commented out once they load again
/// - add `zend_extension=opcache` on PHP < 8.5 if nothing loads it
/// - point `extension_dir` back at this install's `ext/` if it names
///   another version's folder
pub fn reconcile_php_ini(content: &str, t: &PhpTarget<'_>) -> PhpIniChanges {
    let built_in = opcache_built_in(t.version);
    let available = |value: &str| {
        if extension_name(value).eq_ignore_ascii_case("opcache") {
            !built_in && t.opcache_dll
        } else {
            (t.available)(value)
        }
    };
    let mut ch = PhpIniChanges::default();
    let eol = eol_of(content);

    // 1-2. Re-enable what loads again, disable what can't load
    let mut updated = String::with_capacity(content.len() + 256);
    for (body, line_eol) in lines(content) {
        let mut line = body.to_owned();
        let indent = &body[..ws_len(body)];
        // 1. `;extension=x ; disabled by wsv: ...`
        if let Some(rest) = body[indent.len()..].strip_prefix(';')
            && let Some((len, value)) = ext_directive(rest)
            && trim_ws(&rest[len..]).starts_with(WSV_DISABLED_MARK)
            && available(value)
        {
            let directive = &rest[..len];
            ch.enabled.push(directive.trim().to_owned());
            line = format!("{indent}{directive}");
        }
        // 2. Active `extension=x` lines whose DLL is missing
        let rest = &line[indent.len()..];
        if let Some((len, value)) = ext_directive(rest)
            && trim_ws(&rest[len..]).is_empty()
            && !available(value)
        {
            let directive = &rest[..len];
            ch.disabled.push(directive.trim().to_owned());
            line = format!(
                "{indent};{directive} {WSV_DISABLED_MARK} not available in PHP {}",
                t.version
            );
        }
        updated.push_str(&line);
        updated.push_str(line_eol);
    }

    // 3. Load OPcache on PHP < 8.5 if nothing does, matching PHP >= 8.5
    if !built_in && t.opcache_dll && !lines(&updated).any(|(b, _)| loads_opcache(b)) {
        let directive = "zend_extension=opcache";
        let block = format!(
            "; added by wsv: OPcache is a separate extension before PHP 8.5{eol}{directive}"
        );
        let mut offset = 0;
        let mut insert_at = None;
        for (body, line_eol) in lines(&updated) {
            if is_active_extension_line(body) {
                insert_at = Some(offset + body.len());
            }
            offset += body.len() + line_eol.len();
        }
        updated = match insert_at {
            Some(at) => format!("{}{eol}{block}{}", &updated[..at], &updated[at..]),
            None => format!("{}{eol}{block}{eol}", updated.trim_end()),
        };
        ch.enabled.push(directive.to_owned());
    }

    // 4. extension_dir naming another version's folder (first such line only)
    let mut offset = 0;
    let mut replace = None;
    for (body, line_eol) in lines(&updated) {
        if let Some((prefix_len, value)) = extension_dir_line(body) {
            if let Some((new_dir, note)) = (t.retarget_ext_dir)(value.trim()) {
                replace = Some((
                    offset,
                    body.len(),
                    format!("{}\"{new_dir}\"", &body[..prefix_len]),
                ));
                ch.notes.push(note);
            }
            break;
        }
        offset += body.len() + line_eol.len();
    }
    if let Some((at, len, line)) = replace {
        updated.replace_range(at..at + len, &line);
    }

    ch.content = updated;
    ch
}

/// `extension<blanks>=...` at the start of a line (after blanks).
fn is_active_extension_line(body: &str) -> bool {
    trim_ws(body)
        .strip_prefix("extension")
        .is_some_and(|rest| trim_ws(rest).starts_with('='))
}

/// A line that loads OPcache: `zend_extension = [dir/](php_)opcache(.dll)`,
/// optionally quoted and followed by a comment (case-insensitive).
fn loads_opcache(body: &str) -> bool {
    let lower = trim_ws(body).to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("zend_extension") else {
        return false;
    };
    let rest = trim_ws(rest);
    let Some(rest) = rest.strip_prefix('=') else {
        return false;
    };
    let rest = trim_ws(rest);
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    let seg_len = rest.find(['"', ';']).unwrap_or(rest.len());
    let seg = &rest[..seg_len];
    let tail = &rest[seg_len..];
    let value = if tail.starts_with('"') {
        seg
    } else {
        seg.trim_end_matches([' ', '\t'])
    };
    let tail = trim_ws(tail.strip_prefix('"').unwrap_or(tail));
    if !(tail.is_empty() || tail.starts_with(';')) {
        return false;
    }
    let file = value.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = file.strip_prefix("php_").unwrap_or(file);
    let name = name.strip_suffix(".dll").unwrap_or(name);
    name == "opcache"
}

/// `<blanks>extension_dir<blanks>=<blanks>"?value"?<blanks>` → (prefix length, value).
fn extension_dir_line(body: &str) -> Option<(usize, &str)> {
    let indent = ws_len(body);
    let rest = body[indent..].strip_prefix("extension_dir")?;
    let mut i = body.len() - rest.len();
    i += ws_len(&body[i..]);
    if !body[i..].starts_with('=') {
        return None;
    }
    i += 1;
    i += ws_len(&body[i..]);
    let (len, value) = quoted_value(&body[i..])?;
    trim_ws(&body[i + len..]).is_empty().then_some((i, value))
}

/// Extensions WordPress needs, enabled when php.ini is made from
/// php.ini-development.
pub const PHP_EXTENSIONS: [&str; 9] = [
    "curl",
    "fileinfo",
    "gd",
    "mbstring",
    "exif",
    "mysqli",
    "openssl",
    "pdo_mysql",
    "zip",
];

/// Turn php.ini-development into a usable php.ini: `extension_dir = "ext"`,
/// the extensions above, and `cgi.fix_pathinfo=0`.
pub fn php_ini_from_development(content: &str) -> String {
    let mut s = replace_commented(content, "extension_dir", "\"ext\"", false, false, |_| {
        "extension_dir = \"ext\"".into()
    });
    for ext in PHP_EXTENSIONS {
        s = replace_commented(&s, "extension", ext, true, true, |_| {
            format!("extension={ext}")
        });
    }

    // Never execute a script from PATH_INFO (e.g. /upload.jpg/x.php)
    let mut out = String::with_capacity(s.len() + 32);
    let mut done = false;
    for (body, eol) in lines(&s) {
        if !done && is_fix_pathinfo(body) {
            out.push_str("cgi.fix_pathinfo=0");
            done = true;
        } else {
            out.push_str(body);
        }
        out.push_str(eol);
    }
    if !lines(&out).any(|(b, _)| b == "cgi.fix_pathinfo=0") {
        out.push_str("\ncgi.fix_pathinfo=0\n");
    }
    out
}

/// `<blanks>;?<blanks>cgi.fix_pathinfo<blanks>=...`
fn is_fix_pathinfo(body: &str) -> bool {
    let s = trim_ws(body);
    let s = trim_ws(s.strip_prefix(';').unwrap_or(s));
    s.strip_prefix("cgi.fix_pathinfo")
        .is_some_and(|rest| trim_ws(rest).starts_with('='))
}

/// Replace `;<key>\s*=\s*<value>` (with a word boundary after `value` if
/// asked), the first or every occurrence.
fn replace_commented(
    content: &str,
    key: &str,
    value: &str,
    boundary: bool,
    all: bool,
    replacement: impl Fn(&str) -> String,
) -> String {
    let is_space = |b: u8| b.is_ascii_whitespace();
    let mut out = String::with_capacity(content.len());
    let mut cursor = 0;
    let bytes = content.as_bytes();
    let mut i = 0;
    while i < content.len() {
        let matched = (|| {
            let mut j = i;
            if bytes.get(j) != Some(&b';') {
                return None;
            }
            j += 1;
            content[j..].starts_with(key).then_some(())?;
            j += key.len();
            while bytes.get(j).copied().is_some_and(is_space) {
                j += 1;
            }
            (bytes.get(j) == Some(&b'=')).then_some(())?;
            j += 1;
            while bytes.get(j).copied().is_some_and(is_space) {
                j += 1;
            }
            content[j..].starts_with(value).then_some(())?;
            j += value.len();
            if boundary
                && bytes
                    .get(j)
                    .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return None;
            }
            Some(j)
        })();
        match matched {
            Some(end) => {
                out.push_str(&content[cursor..i]);
                out.push_str(&replacement(&content[i..end]));
                cursor = end;
                i = end;
                if !all {
                    break;
                }
            }
            None => i += content[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out.push_str(&content[cursor..]);
    out
}

/// A blueprint my.ini with `basedir` pointed at this install (backslashes).
pub fn my_ini_from_blueprint(content: &str, install: &str) -> String {
    let lower = content.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find("basedir").map(|p| p + from) {
        let after = pos + "basedir".len();
        let rest = &content[after..];
        let eq = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        if let Some(value) = rest[eq..].strip_prefix('=') {
            let value_start = after + eq + 1 + ws_len(value);
            let line_end = content[value_start..]
                .find(['\r', '\n'])
                .map_or(content.len(), |e| value_start + e);
            if line_end > value_start {
                return format!(
                    "{}basedir={}{}",
                    &content[..pos],
                    install.replace('/', "\\"),
                    &content[line_end..]
                );
            }
        }
        from = after;
    }
    content.to_owned()
}

/// A minimal my.ini for a fresh MySQL install, bound to loopback.
pub fn default_my_ini(base: &str, port: u16) -> String {
    format!(
        "[mysqld]
basedir={base}
datadir={base}/data
port={port}
bind-address=127.0.0.1
mysqlx-bind-address=127.0.0.1
character-set-server=utf8mb4
log-error={base}/data/mysql-error.log

[client]
port={port}
default-character-set=utf8mb4
"
    )
}

/// Add `server_names_hash_bucket_size 64;` (long `.local` names) and the
/// `include <sites.conf>;` line to the main nginx.conf, if missing.
pub fn configure_nginx_conf(content: &str, sites_conf: &str) -> String {
    let mut content = content.to_owned();

    if !has_bucket_size(&content) {
        let mut offset = 0;
        let mut at = None;
        for (body, eol) in lines(&content) {
            if let Some(rest) = body.strip_prefix("http")
                && trim_ws(rest).starts_with('{')
            {
                at = Some(offset + body.len() - trim_ws(rest).len() + 1);
                break;
            }
            offset += body.len() + eol.len();
        }
        if let Some(at) = at {
            content.insert_str(at, "\n\tserver_names_hash_bucket_size 64;");
        }
    }

    let wanted = sites_conf.replace('\\', "/").to_lowercase();
    let has_include = lines(&content).any(|(body, _)| {
        include_target(body.trim()).is_some_and(|t| t.replace('\\', "/").to_lowercase() == wanted)
    });
    if !has_include && let Some(brace) = content.rfind('}') {
        content.insert_str(
            brace,
            &format!(
                "\n    # Include individual site configurations\n    include {};\n",
                sites_conf.replace('\\', "/")
            ),
        );
    }
    content
}

/// `server_names_hash_bucket_size<whitespace><digit>` anywhere (case-insensitive).
fn has_bucket_size(content: &str) -> bool {
    let lower = content.to_ascii_lowercase();
    lower
        .match_indices("server_names_hash_bucket_size")
        .any(|(i, m)| {
            let rest = &lower[i + m.len()..];
            let t = rest.trim_start();
            t.len() < rest.len() && t.starts_with(|c: char| c.is_ascii_digit())
        })
}

/// The path in `include "path";` (quotes optional).
fn include_target(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("include")?;
    let t = rest.trim_start();
    if t.len() == rest.len() {
        return None;
    }
    let t = t.strip_prefix(['"', '\'']).unwrap_or(t);
    let end = t.find(['"', '\'', ';'])?;
    let path = t[..end].trim_end();
    let tail = t[end..].strip_prefix(['"', '\'']).unwrap_or(&t[end..]);
    (!path.is_empty() && tail.trim_start().starts_with(';')).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target<'a>(
        version: &'a str,
        opcache_dll: bool,
        retarget: &'a dyn Fn(&str) -> Option<(String, String)>,
        available: &'a dyn Fn(&str) -> bool,
    ) -> PhpTarget<'a> {
        PhpTarget {
            version,
            available,
            opcache_dll,
            retarget_ext_dir: retarget,
        }
    }

    fn has(dlls: &[&str], value: &str) -> bool {
        dlls.iter()
            .any(|d| d.eq_ignore_ascii_case(extension_name(value)))
    }

    const NO_RETARGET: &dyn Fn(&str) -> Option<(String, String)> = &|_| None;

    #[test]
    fn extension_names() {
        assert_eq!(extension_name("gd"), "gd");
        assert_eq!(extension_name(" php_gd.dll "), "gd");
        assert_eq!(extension_name("C:\\php\\ext\\php_xdebug.DLL"), "xdebug");
        assert_eq!(extension_name("ext/opcache"), "opcache");
    }

    #[test]
    fn opcache_versions() {
        assert!(!opcache_built_in("8.4.28"));
        assert!(opcache_built_in("8.5.0"));
        assert!(opcache_built_in("8.6"));
        assert!(opcache_built_in("9.0.0"));
        assert!(!opcache_built_in("7.4.33"));
    }

    #[test]
    fn disables_missing_and_reenables_available() {
        let dlls = ["gd", "curl"];
        let avail = |v: &str| has(&dlls, v);
        let t = target("8.6.0", false, NO_RETARGET, &avail);
        let ini = "[PHP]\r\nextension=gd\r\n  extension = \"imap\"  \r\n;extension=curl ; disabled by wsv: not available in PHP 8.2.1\r\nzend_extension=opcache\r\nextension=gd ; comment\r\nextension_dir = \"ext\"\r\n";
        let ch = reconcile_php_ini(ini, &t);
        assert_eq!(
            ch.content,
            "[PHP]\r\nextension=gd\r\n  ;extension = \"imap\" ; disabled by wsv: not available in PHP 8.6.0\r\nextension=curl\r\n;zend_extension=opcache ; disabled by wsv: not available in PHP 8.6.0\r\nextension=gd ; comment\r\nextension_dir = \"ext\"\r\n"
        );
        assert_eq!(
            ch.disabled,
            ["extension = \"imap\"", "zend_extension=opcache"]
        );
        assert_eq!(ch.enabled, ["extension=curl"]);

        // Going back to 8.4 re-enables OPcache (its DLL exists there) and keeps imap off
        let avail84 = |v: &str| has(&["gd", "curl"], v);
        let t84 = target("8.4.28", true, NO_RETARGET, &avail84);
        let back = reconcile_php_ini(&ch.content, &t84);
        assert!(back.content.contains("\r\nzend_extension=opcache\r\n"));
        assert!(
            back.content
                .contains(";extension = \"imap\" ; disabled by wsv: not available in PHP 8.6.0")
        );
        assert_eq!(back.enabled, ["zend_extension=opcache"]);
        // Idempotent
        let again = reconcile_php_ini(&back.content, &t84);
        assert_eq!(again.content, back.content);
        assert!(again.enabled.is_empty() && again.disabled.is_empty());
    }

    #[test]
    fn adds_opcache_before_8_5() {
        let avail = |_: &str| true;
        let t = target("8.4.28", true, NO_RETARGET, &avail);
        let ini = "[PHP]\nextension=gd\nextension=curl\n\n[Date]\n";
        let ch = reconcile_php_ini(ini, &t);
        assert_eq!(
            ch.content,
            "[PHP]\nextension=gd\nextension=curl\n; added by wsv: OPcache is a separate extension before PHP 8.5\nzend_extension=opcache\n\n[Date]\n"
        );
        // Nothing to anchor on: appended at the end
        let ch = reconcile_php_ini("[PHP]\n\n", &t);
        assert_eq!(
            ch.content,
            "[PHP]\n; added by wsv: OPcache is a separate extension before PHP 8.5\nzend_extension=opcache\n"
        );
        // Already loaded (any spelling) → unchanged
        for line in [
            "zend_extension=opcache",
            "zend_extension = \"C:\\php\\ext\\php_opcache.dll\" ; on",
            "Zend_Extension=OPCACHE.dll",
        ] {
            let ini = format!("[PHP]\n{line}\n");
            assert_eq!(reconcile_php_ini(&ini, &t).content, ini, "{line}");
        }
    }

    #[test]
    fn retargets_extension_dir() {
        let avail = |_: &str| true;
        let retarget = |v: &str| {
            (v == "C:\\tools\\php\\php-8.4.28\\ext").then(|| {
                (
                    "C:\\tools\\php\\php-default\\ext".to_owned(),
                    "note".to_owned(),
                )
            })
        };
        let t = target("8.6.0", false, &retarget, &avail);
        let ini = "; extension_dir = \"x\"\nextension_dir = \"C:\\tools\\php\\php-8.4.28\\ext\"  \nextension_dir = \"C:\\tools\\php\\php-8.4.28\\ext\"\n";
        let ch = reconcile_php_ini(ini, &t);
        assert_eq!(
            ch.content,
            "; extension_dir = \"x\"\nextension_dir = \"C:\\tools\\php\\php-default\\ext\"\nextension_dir = \"C:\\tools\\php\\php-8.4.28\\ext\"\n"
        );
        assert_eq!(ch.notes, ["note"]);
    }

    #[test]
    fn development_ini() {
        let dev = ";extension_dir = \"ext\"\n;extension=curl\n;extension=gd\n;extension=gettext\n;extension=zip\n;extension=zipper\n; cgi.fix_pathinfo=1\n";
        assert_eq!(
            php_ini_from_development(dev),
            "extension_dir = \"ext\"\nextension=curl\nextension=gd\n;extension=gettext\nextension=zip\n;extension=zipper\ncgi.fix_pathinfo=0\n"
        );
        assert_eq!(
            php_ini_from_development("[PHP]"),
            "[PHP]\ncgi.fix_pathinfo=0\n"
        );
    }

    #[test]
    fn my_ini_basedir() {
        assert_eq!(
            my_ini_from_blueprint(
                "[mysqld]\r\nBaseDir = D:/old\r\nport=3306\r\n",
                "C:/t/mysql-default"
            ),
            "[mysqld]\r\nbasedir=C:\\t\\mysql-default\r\nport=3306\r\n"
        );
        assert_eq!(my_ini_from_blueprint("[mysqld]\n", "C:/x"), "[mysqld]\n");
        assert!(
            default_my_ini("C:/m", 3306)
                .contains("bind-address=127.0.0.1\nmysqlx-bind-address=127.0.0.1\n")
        );
    }

    #[test]
    fn nginx_conf() {
        let conf = "worker_processes 1;\nhttp {\n    include mime.types;\n    server {\n    }\n}\n";
        let out = configure_nginx_conf(conf, "C:\\ProgramData\\nginx/sites.conf");
        assert_eq!(
            out,
            "worker_processes 1;\nhttp {\n\tserver_names_hash_bucket_size 64;\n    include mime.types;\n    server {\n    }\n\n    # Include individual site configurations\n    include C:/ProgramData/nginx/sites.conf;\n}\n"
        );
        // Idempotent, include matched case-insensitively and with quotes
        assert_eq!(
            configure_nginx_conf(&out, "c:/programdata/NGINX/sites.conf"),
            out
        );
        let quoted =
            "http {\nserver_names_hash_bucket_size  128;\n  include \"C:/x/sites.conf\" ;\n}\n";
        assert_eq!(configure_nginx_conf(quoted, "C:/x/sites.conf"), quoted);
    }

    #[test]
    fn include_targets() {
        assert_eq!(include_target("include a/b.conf;"), Some("a/b.conf"));
        assert_eq!(include_target("include  'a b.conf' ;"), Some("a b.conf"));
        assert_eq!(include_target("includes x;"), None);
        assert_eq!(include_target("include x"), None);
    }
}
