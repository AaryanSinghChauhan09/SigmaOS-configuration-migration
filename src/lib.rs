#![forbid(unsafe_code)]
//! SigmaOS-configuration-migration — config format migration planner.
//!
//! Detects source format (INI/sysctl/json/hosts/custom key=value),
//! plans a migration to a target format, and emits the transformed
//! document with per-key mapping report.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFormat {
    Ini,
    Sysctl,
    Json,
    Hosts,
    KeyValue,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetFormat {
    Ini,
    Sysctl,
    KeyValue,
    Json,
}

#[derive(Debug, Clone)]
pub struct MigrationPlan {
    pub source: SourceFormat,
    pub target: TargetFormat,
    pub entries: Vec<(String, String)>, // flattened key → value
    pub unmapped: Vec<String>,          // keys that couldn't convert
}

/// Flatten INI to key→value with section prefix "section.key".
pub fn flatten_ini(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut section = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].to_string();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = if section.is_empty() {
                k.trim().to_string()
            } else {
                format!("{section}.{}", k.trim())
            };
            out.push((key, v.trim().to_string()));
        }
    }
    out
}

/// Flatten sysctl.conf: "net.ipv4.ip_forward = 1" → key/value.
pub fn flatten_sysctl(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect()
}

/// Flatten key=value files (no section).
pub fn flatten_keyvalue(text: &str) -> Vec<(String, String)> {
    flatten_ini(text)
        .into_iter()
        .filter(|(k, _)| !k.contains('.'))
        .collect()
}

/// Detect source format from content.
pub fn detect_source(name: &str, text: &str) -> SourceFormat {
    let n = name.to_lowercase();
    if n.ends_with(".json") {
        return SourceFormat::Json;
    }
    if n.contains("sysctl") {
        return SourceFormat::Sysctl;
    }
    if n.contains("hosts") {
        return SourceFormat::Hosts;
    }
    if text
        .lines()
        .any(|l| l.trim().starts_with('[') && l.trim().ends_with(']'))
    {
        return SourceFormat::Ini;
    }
    if text.lines().any(|l| l.contains('=') && l.contains('.')) {
        return SourceFormat::Sysctl;
    }
    if text.lines().any(|l| l.contains('=')) {
        return SourceFormat::KeyValue;
    }
    SourceFormat::Unknown
}

/// Build migration plan: flatten source → target renderer.
pub fn plan(
    source: SourceFormat,
    target: TargetFormat,
    entries: Vec<(String, String)>,
) -> MigrationPlan {
    let mut unmapped = Vec::new();
    // sysctl target requires dotted keys
    if target == TargetFormat::Sysctl {
        for (k, _) in &entries {
            if !k.contains('.') {
                unmapped.push(k.clone());
            }
        }
    }
    MigrationPlan {
        source,
        target,
        entries,
        unmapped,
    }
}

/// Render plan to target format.
pub fn render(p: &MigrationPlan) -> String {
    match p.target {
        TargetFormat::Ini => {
            let mut by_section: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
            for (k, v) in &p.entries {
                let (sec, key) = if let Some((s, k)) = k.split_once('.') {
                    (s.to_string(), k.to_string())
                } else {
                    (String::new(), k.clone())
                };
                by_section.entry(sec).or_default().push((key, v.clone()));
            }
            let mut out = String::new();
            for (sec, kvs) in by_section {
                if !sec.is_empty() {
                    out.push_str(&format!("[{sec}]\n"));
                }
                for (k, v) in kvs {
                    out.push_str(&format!("{k}={v}\n"));
                }
                out.push('\n');
            }
            out
        }
        TargetFormat::Sysctl => {
            let mut out = String::new();
            for (k, v) in &p.entries {
                if !p.unmapped.contains(k) {
                    out.push_str(&format!("{k} = {v}\n"));
                }
            }
            out
        }
        TargetFormat::KeyValue => p
            .entries
            .iter()
            .map(|(k, v)| format!("{k}={v}\n"))
            .collect(),
        TargetFormat::Json => {
            let mut out = String::from("{\n");
            for (i, (k, v)) in p.entries.iter().enumerate() {
                let comma = if i + 1 < p.entries.len() { "," } else { "" };
                out.push_str(&format!("  \"{k}\": \"{v}\"{comma}\n"));
            }
            out.push_str("}\n");
            out
        }
    }
}

/// Full migration: detect → flatten → plan → render.
pub fn migrate(name: &str, text: &str, target: TargetFormat) -> Result<String, String> {
    let source = detect_source(name, text);
    let entries = match source {
        SourceFormat::Ini => flatten_ini(text),
        SourceFormat::Sysctl => flatten_sysctl(text),
        SourceFormat::KeyValue => flatten_keyvalue(text),
        SourceFormat::Json | SourceFormat::Hosts | SourceFormat::Unknown => {
            return Err(format!("unsupported source format: {source:?}"));
        }
    };
    let plan = plan(source, target, entries);
    Ok(render(&plan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_ini_sections_t() {
        let t = "[server]\nhost=example.com\nport=8080\n\n[client]\ntimeout=30\n";
        let v = flatten_ini(t);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].0, "server.host");
        assert_eq!(v[2].0, "client.timeout");
    }

    #[test]
    fn flatten_sysctl_t() {
        let t = "net.ipv4.ip_forward = 1\n# comment\nkernel.hostname = test\n";
        let v = flatten_sysctl(t);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], ("net.ipv4.ip_forward".to_string(), "1".to_string()));
    }

    #[test]
    fn detect_formats_t() {
        assert_eq!(detect_source("x.ini", "[s]\nk=v\n"), SourceFormat::Ini);
        assert_eq!(
            detect_source("sysctl.conf", "a.b = 1\n"),
            SourceFormat::Sysctl
        );
        assert_eq!(
            detect_source("app.conf", "key=value\n"),
            SourceFormat::KeyValue
        );
    }

    #[test]
    fn migrate_ini_to_json_t() {
        let t = "[s]\nk=v\n";
        let out = migrate("x.ini", t, TargetFormat::Json).unwrap();
        assert!(out.contains("\"s.k\": \"v\""));
    }

    #[test]
    fn migrate_sysctl_unmapped_t() {
        let t = "plain = 1\nnet.ip = 2\n";
        let out = migrate("sysctl.conf", t, TargetFormat::Sysctl).unwrap();
        assert!(out.contains("net.ip = 2"));
        assert!(!out.contains("plain"));
    }
}
