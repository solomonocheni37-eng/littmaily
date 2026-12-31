//! Minimal iCalendar / vCard parsing and rewriting for the DAV surfaces.
//! Raw objects stay the source of truth; edits replace only the fields the
//! editor owns so unknown properties (attendees, alarms, X-*) survive.

use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone, Utc};

#[derive(Clone, Debug, Default)]
pub struct ParsedEvent {
    pub summary: String,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub all_day: bool,
    pub location: String,
    pub description: String,
    pub recurring: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedContact {
    pub name: String,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub org: String,
    pub note: String,
}

fn unfold(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in raw.replace("\r\n", "\n").replace('\r', "\n").lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !out.is_empty() {
            let last = out.len() - 1;
            out[last].push_str(&line[1..]);
        } else if !line.trim().is_empty() {
            out.push(line.trim_end().to_string());
        }
    }
    out
}

/// (name, params, value) with group prefixes stripped and name uppercased.
fn split_prop(line: &str) -> Option<(String, String, String)> {
    let (head, value) = line.split_once(':')?;
    let mut parts = head.split(';');
    let raw_name = parts.next()?.trim();
    let name = raw_name
        .rsplit('.')
        .next()
        .unwrap_or(raw_name)
        .to_ascii_uppercase();
    let params = parts.collect::<Vec<_>>().join(";");
    Some((name, params, value.to_string()))
}

pub fn unescape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            _ => out.push(c),
        }
    }
    out
}

fn fold_line(line: &str) -> String {
    if line.chars().count() <= 73 {
        return line.to_string();
    }
    let mut out = String::new();
    let mut col = 0usize;
    for c in line.chars() {
        if col >= 72 {
            out.push_str("\r\n ");
            col = 1;
        }
        out.push(c);
        col += 1;
    }
    out
}

fn join_lines(lines: &[String]) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(&fold_line(l));
        out.push_str("\r\n");
    }
    out
}

fn local_ts(ndt: NaiveDateTime) -> Option<i64> {
    Local
        .from_local_datetime(&ndt)
        .earliest()
        .map(|d| d.timestamp())
}

fn parse_dt(value: &str, params: &str) -> Option<(i64, bool)> {
    let v = value.trim();
    let date_only = params.to_ascii_uppercase().contains("VALUE=DATE")
        || (v.len() == 8 && v.chars().all(|c| c.is_ascii_digit()));
    if date_only {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return local_ts(d.and_hms_opt(0, 0, 0)?).map(|t| (t, true));
    }
    let utc = v.ends_with('Z') || v.ends_with('z');
    let core = v.trim_end_matches(['Z', 'z']);
    let ndt = NaiveDateTime::parse_from_str(core, "%Y%m%dT%H%M%S")
        .or_else(|_| NaiveDateTime::parse_from_str(core, "%Y%m%dT%H%M"))
        .or_else(|_| NaiveDateTime::parse_from_str(core, "%Y-%m-%dT%H:%M:%S"))
        .ok()?;
    if utc {
        Some((Utc.from_utc_datetime(&ndt).timestamp(), false))
    } else {
        // Floating / TZID times: TZID offsets are not resolved in this
        // slice, so the wall time is read in the local zone.
        local_ts(ndt).map(|t| (t, false))
    }
}

pub fn parse_event(raw: &str) -> ParsedEvent {
    let mut ev = ParsedEvent {
        summary: "(No title)".to_string(),
        ..Default::default()
    };
    let mut in_event = false;
    let mut seen_event = false;
    for line in unfold(raw) {
        let Some((name, params, value)) = split_prop(&line) else {
            continue;
        };
        match name.as_str() {
            "BEGIN" if value.trim().eq_ignore_ascii_case("VEVENT") => {
                if seen_event {
                    break;
                }
                in_event = true;
                seen_event = true;
            }
            "END" if value.trim().eq_ignore_ascii_case("VEVENT") => break,
            _ if !in_event => {}
            "SUMMARY" => ev.summary = unescape_text(value.trim()),
            "LOCATION" => ev.location = unescape_text(value.trim()),
            "DESCRIPTION" => ev.description = unescape_text(value.trim()),
            "RRULE" => ev.recurring = true,
            "DTSTART" => {
                if let Some((t, all_day)) = parse_dt(&value, &params) {
                    ev.start = Some(t);
                    ev.all_day = all_day;
                }
            }
            "DTEND" => {
                if let Some((t, _)) = parse_dt(&value, &params) {
                    ev.end = Some(t);
                }
            }
            _ => {}
        }
    }
    if ev.end.is_none() {
        if let Some(s) = ev.start {
            ev.end = Some(s + if ev.all_day { 86_400 } else { 3_600 });
        }
    }
    if ev.summary.trim().is_empty() {
        ev.summary = "(No title)".to_string();
    }
    ev
}

pub fn parse_contact(raw: &str) -> ParsedContact {
    let mut c = ParsedContact::default();
    let mut structured_name = String::new();
    for line in unfold(raw) {
        let Some((name, _params, value)) = split_prop(&line) else {
            continue;
        };
        let v = value.trim();
        match name.as_str() {
            "FN" => c.name = unescape_text(v),
            "N" => {
                let parts: Vec<&str> = v.split(';').collect();
                let family = parts.first().copied().unwrap_or("");
                let given = parts.get(1).copied().unwrap_or("");
                structured_name = format!("{} {}", unescape_text(given), unescape_text(family))
                    .trim()
                    .to_string();
            }
            "EMAIL" => {
                let e = v.trim_start_matches("mailto:").trim().to_string();
                if !e.is_empty() && !c.emails.iter().any(|x| x.eq_ignore_ascii_case(&e)) {
                    c.emails.push(e);
                }
            }
            "TEL" => {
                let p = v.trim_start_matches("tel:").trim().to_string();
                if !p.is_empty() && !c.phones.contains(&p) {
                    c.phones.push(p);
                }
            }
            "ORG" => {
                c.org = unescape_text(v.split(';').next().unwrap_or("").trim());
            }
            "NOTE" => c.note = unescape_text(v),
            _ => {}
        }
    }
    if c.name.trim().is_empty() {
        c.name = structured_name;
    }
    if c.name.trim().is_empty() {
        c.name = c
            .emails
            .first()
            .cloned()
            .unwrap_or_else(|| "(No name)".to_string());
    }
    c
}

fn fmt_dt(ts: i64, all_day: bool) -> String {
    if all_day {
        let d = Local.timestamp_opt(ts, 0).earliest();
        match d {
            Some(d) => format!(";VALUE=DATE:{}", d.format("%Y%m%d")),
            None => ";VALUE=DATE:19700101".to_string(),
        }
    } else {
        let d = Utc.timestamp_opt(ts, 0).earliest();
        match d {
            Some(d) => format!(":{}", d.format("%Y%m%dT%H%M%SZ")),
            None => ":19700101T000000Z".to_string(),
        }
    }
}

fn event_lines(
    uid: &str,
    summary: &str,
    start: i64,
    end: i64,
    all_day: bool,
    location: &str,
    description: &str,
) -> Vec<String> {
    let mut lines = vec![
        format!("UID:{}", uid),
        format!("DTSTAMP:{}", Utc::now().format("%Y%m%dT%H%M%SZ")),
        format!("SUMMARY:{}", escape_text(summary.trim())),
        format!("DTSTART{}", fmt_dt(start, all_day)),
        format!("DTEND{}", fmt_dt(end, all_day)),
    ];
    if !location.trim().is_empty() {
        lines.push(format!("LOCATION:{}", escape_text(location.trim())));
    }
    if !description.trim().is_empty() {
        lines.push(format!("DESCRIPTION:{}", escape_text(description.trim())));
    }
    lines
}

pub fn build_event(
    uid: &str,
    summary: &str,
    start: i64,
    end: i64,
    all_day: bool,
    location: &str,
    description: &str,
) -> String {
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//Littmaily//EN".to_string(),
        "BEGIN:VEVENT".to_string(),
    ];
    lines.extend(event_lines(
        uid,
        summary,
        start,
        end,
        all_day,
        location,
        description,
    ));
    lines.push("END:VEVENT".to_string());
    lines.push("END:VCALENDAR".to_string());
    join_lines(&lines)
}

/// Rewrite the editor-owned fields inside an existing object, preserving
/// everything else (attendees, alarms, recurrence, X- properties).
pub fn update_event(
    raw: &str,
    uid: &str,
    summary: &str,
    start: i64,
    end: i64,
    all_day: bool,
    location: &str,
    description: &str,
) -> String {
    let owned = [
        "UID",
        "DTSTAMP",
        "SUMMARY",
        "DTSTART",
        "DTEND",
        "LOCATION",
        "DESCRIPTION",
    ];
    let mut lines: Vec<String> = Vec::new();
    let mut in_event = false;
    let mut inserted = false;
    for line in unfold(raw) {
        let prop = split_prop(&line);
        let (name, value) = match &prop {
            Some((n, _, v)) => (n.as_str(), v.trim()),
            None => ("", ""),
        };
        if name == "BEGIN" && value.eq_ignore_ascii_case("VEVENT") {
            in_event = true;
            lines.push(line);
            continue;
        }
        if name == "END" && value.eq_ignore_ascii_case("VEVENT") {
            if in_event && !inserted {
                lines.extend(event_lines(
                    uid,
                    summary,
                    start,
                    end,
                    all_day,
                    location,
                    description,
                ));
                inserted = true;
            }
            in_event = false;
            lines.push(line);
            continue;
        }
        if in_event && owned.contains(&name) {
            continue;
        }
        lines.push(line);
    }
    if !inserted {
        return build_event(uid, summary, start, end, all_day, location, description);
    }
    join_lines(&lines)
}

fn contact_lines(
    uid: &str,
    name: &str,
    emails: &[String],
    phones: &[String],
    org: &str,
    note: &str,
) -> Vec<String> {
    let mut lines = vec![
        format!("UID:{}", uid),
        format!("FN:{}", escape_text(name.trim())),
    ];
    for e in emails {
        if !e.trim().is_empty() {
            lines.push(format!("EMAIL:{}", e.trim()));
        }
    }
    for p in phones {
        if !p.trim().is_empty() {
            lines.push(format!("TEL:{}", p.trim()));
        }
    }
    if !org.trim().is_empty() {
        lines.push(format!("ORG:{}", escape_text(org.trim())));
    }
    if !note.trim().is_empty() {
        lines.push(format!("NOTE:{}", escape_text(note.trim())));
    }
    lines
}

pub fn build_contact(
    uid: &str,
    name: &str,
    emails: &[String],
    phones: &[String],
    org: &str,
    note: &str,
) -> String {
    let mut lines = vec!["BEGIN:VCARD".to_string(), "VERSION:3.0".to_string()];
    lines.extend(contact_lines(uid, name, emails, phones, org, note));
    lines.push("END:VCARD".to_string());
    join_lines(&lines)
}

pub fn update_contact(
    raw: &str,
    uid: &str,
    name: &str,
    emails: &[String],
    phones: &[String],
    org: &str,
    note: &str,
) -> String {
    let owned = ["UID", "FN", "EMAIL", "TEL", "ORG", "NOTE"];
    let mut lines: Vec<String> = Vec::new();
    let mut inserted = false;
    let mut has_version = false;
    for line in unfold(raw) {
        let prop = split_prop(&line);
        let (prop_name, value) = match &prop {
            Some((n, _, v)) => (n.as_str(), v.trim()),
            None => ("", ""),
        };
        if prop_name == "VERSION" {
            has_version = true;
        }
        if prop_name == "END" && value.eq_ignore_ascii_case("VCARD") {
            if !has_version {
                lines.insert(1.min(lines.len()), "VERSION:3.0".to_string());
            }
            if !inserted {
                lines.extend(contact_lines(uid, name, emails, phones, org, note));
                inserted = true;
            }
            lines.push(line);
            continue;
        }
        if owned.contains(&prop_name) {
            continue;
        }
        lines.push(line);
    }
    if !inserted {
        return build_contact(uid, name, emails, phones, org, note);
    }
    join_lines(&lines)
}

// ---------- editor input / display helpers ----------

pub fn date_input(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .earliest()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

pub fn time_input(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .earliest()
        .map(|d| d.format("%H:%M").to_string())
        .unwrap_or_else(|| "09:00".to_string())
}

pub fn timestamp_from(date: &str, time: &str) -> Option<i64> {
    let d = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
    let t = chrono::NaiveTime::parse_from_str(time.trim(), "%H:%M")
        .or_else(|_| chrono::NaiveTime::parse_from_str(time.trim(), "%H:%M:%S"))
        .ok()?;
    local_ts(d.and_time(t))
}

pub fn day_start(ts: i64) -> i64 {
    let d = Local.timestamp_opt(ts, 0).earliest();
    match d {
        Some(d) => local_ts(d.date_naive().and_hms_opt(0, 0, 0).unwrap()).unwrap_or(ts),
        None => ts,
    }
}

pub fn fmt_day_label(ts: i64, now: i64) -> String {
    let day = day_start(ts);
    let today = day_start(now);
    if day == today {
        return "Today".to_string();
    }
    if day == today + 86_400 {
        return "Tomorrow".to_string();
    }
    if day == today - 86_400 {
        return "Yesterday".to_string();
    }
    Local
        .timestamp_opt(ts, 0)
        .earliest()
        .map(|d| d.format("%a %d %b %Y").to_string())
        .unwrap_or_default()
}

pub fn fmt_time(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .earliest()
        .map(|d| d.format("%H:%M").to_string())
        .unwrap_or_default()
}

pub fn fmt_event_when(start: Option<i64>, end: Option<i64>, all_day: bool) -> String {
    let (Some(s), Some(e)) = (start, end) else {
        return "No date".to_string();
    };
    if all_day {
        let last = e - 86_400;
        if day_start(last) <= day_start(s) {
            format!("{} · all day", fmt_day_label(s, Utc::now().timestamp()))
        } else {
            format!(
                "{} – {} · all day",
                fmt_day_label(s, Utc::now().timestamp()),
                fmt_day_label(last, Utc::now().timestamp())
            )
        }
    } else if day_start(s) == day_start(e) {
        format!(
            "{} · {}–{}",
            fmt_day_label(s, Utc::now().timestamp()),
            fmt_time(s),
            fmt_time(e)
        )
    } else {
        format!(
            "{} {} – {} {}",
            fmt_day_label(s, Utc::now().timestamp()),
            fmt_time(s),
            fmt_day_label(e, Utc::now().timestamp()),
            fmt_time(e)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_folded_escaped_event() {
        let raw = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:u1\r\nSUMMARY:Team\\, sync\r\n  continued\r\nDTSTART:20270105T090000Z\r\nDTEND:20270105T100000Z\r\nLOCATION:Room\\; 2\r\nRRULE:FREQ=WEEKLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let ev = parse_event(raw);
        assert_eq!(ev.summary, "Team, sync continued");
        assert_eq!(ev.location, "Room; 2");
        assert!(ev.recurring);
        assert!(!ev.all_day);
        assert_eq!(ev.end.unwrap() - ev.start.unwrap(), 3600);
    }

    #[test]
    fn parses_all_day_and_contact() {
        let ev = parse_event(
            "BEGIN:VEVENT\nUID:u2\nSUMMARY:Holiday\nDTSTART;VALUE=DATE:20270101\nEND:VEVENT\n",
        );
        assert!(ev.all_day);
        assert_eq!(ev.end.unwrap() - ev.start.unwrap(), 86_400);

        let c = parse_contact(
            "BEGIN:VCARD\nVERSION:3.0\nFN:Ada Lovelace\nEMAIL;TYPE=WORK:ada@example.com\nTEL:+234 800 000 0000\nORG:Analytical Engines;R&D\nEND:VCARD\n",
        );
        assert_eq!(c.name, "Ada Lovelace");
        assert_eq!(c.emails, vec!["ada@example.com".to_string()]);
        assert_eq!(c.org, "Analytical Engines");
    }

    #[test]
    fn update_preserves_unknown_props() {
        let raw = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:u1\nSUMMARY:Old\nDTSTART:20270105T090000Z\nX-CUSTOM:keep-me\nATTENDEE:mailto:a@example.com\nEND:VEVENT\nEND:VCALENDAR\n";
        let out = update_event(
            raw,
            "u1",
            "New",
            1_800_000_000,
            1_800_003_600,
            false,
            "",
            "",
        );
        assert!(out.contains("SUMMARY:New"));
        assert!(out.contains("X-CUSTOM:keep-me"));
        assert!(out.contains("ATTENDEE:mailto:a@example.com"));
        assert!(!out.contains("SUMMARY:Old"));

        let card = "BEGIN:VCARD\nVERSION:4.0\nUID:c1\nFN:Old\nEMAIL:old@example.com\nX-ABLABEL:friend\nEND:VCARD\n";
        let out = update_contact(
            card,
            "c1",
            "New Name",
            &["new@example.com".to_string()],
            &[],
            "",
            "",
        );
        assert!(out.contains("FN:New Name"));
        assert!(out.contains("X-ABLABEL:friend"));
        assert!(!out.contains("old@example.com"));
    }

    #[test]
    fn build_roundtrips() {
        let raw = build_event(
            "u9",
            "Lunch",
            1_800_000_000,
            1_800_003_600,
            false,
            "Cafe",
            "",
        );
        let ev = parse_event(&raw);
        assert_eq!(ev.summary, "Lunch");
        assert_eq!(ev.start, Some(1_800_000_000));
        let card = build_contact(
            "c9",
            "Grace",
            &["g@example.com".to_string()],
            &[],
            "",
            "note",
        );
        assert_eq!(parse_contact(&card).name, "Grace");
    }
}
