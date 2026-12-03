//! Reload Skript scripts from the file editor and report their errors.
//!
//! `POST /v0/servers/{id}/skript/reload` runs `skript reload <script>` over
//! RCON and parses Skript's messages into errors with line numbers, which the
//! editor shows as markers. Skript answers the command sender, so the messages
//! normally arrive in the RCON response; when a reload finishes after the
//! command returns (asynchronous script loading), the server log is read too.

use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
};
use axum_extra::extract::cookie::CookieJar;
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    auth::{ApiError, bad_request, conflict, current_user, internal},
    containers::{ServerKind, strip_formatting},
    permissions::Permission,
    servers::{ready_container_access, require_permission},
};

/// Folder (below `/data`) that holds the scripts Skript loads.
const SCRIPTS_DIR: &str = "plugins/Skript/scripts/";
/// How long to wait for an asynchronous reload to report its result.
const LOG_WAIT: Duration = Duration::from_secs(10);
const LOG_POLL: Duration = Duration::from_millis(500);
const MAX_OUTPUT_CHARS: usize = 8000;

#[derive(Debug, Deserialize)]
pub struct ReloadInput {
    /// Path of the script below `/data`, e.g. `plugins/Skript/scripts/warp.sk`.
    path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// One problem Skript reported, with its 1-based line when known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScriptProblem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub message: String,
    /// The source line Skript quoted, when it did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub severity: Severity,
}

#[derive(Debug, Serialize)]
pub struct ReloadResponse {
    /// Script name as Skript knows it, e.g. `warp.sk` or `shop/items.sk`.
    script: String,
    /// True when Skript reported no errors.
    ok: bool,
    /// Skript reported a result (success or errors) for the reload.
    finished: bool,
    problems: Vec<ScriptProblem>,
    /// Skript's messages without colour codes, for display.
    output: String,
}

/// The script name to pass to `skript reload`, or an error for paths outside
/// the scripts folder or with characters that do not belong in a command.
pub fn script_name(path: &str) -> Result<String, String> {
    let path = path.trim().trim_start_matches('/');
    let lower = path.to_ascii_lowercase();
    if !lower.starts_with(&SCRIPTS_DIR.to_ascii_lowercase()) {
        return Err(format!("Only scripts in {SCRIPTS_DIR} can be reloaded."));
    }
    let name = &path[SCRIPTS_DIR.len()..];
    if name.is_empty() || !lower.ends_with(".sk") {
        return Err("Choose a .sk script file.".into());
    }
    if name
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err("That script path is not valid.".into());
    }
    if name
        .chars()
        .any(|ch| ch.is_control() || ch == '"' || ch == '\\')
    {
        return Err(
            "Script names cannot contain control characters, quotes or backslashes.".into(),
        );
    }
    Ok(name.to_string())
}

/// Whether Skript printed the final line of a reload of `script`.
fn reload_finished(output: &str, script: &str) -> bool {
    let file = script.rsplit('/').next().unwrap_or(script).to_lowercase();
    output.lines().any(|line| {
        let line = line.to_lowercase();
        line.contains(&file)
            && (line.contains("successfully reloaded")
                || line.contains("reloaded ")
                || line.contains("while reloading")
                || line.contains("error while reloading")
                || line.contains("errors while reloading"))
    })
}

/// Parse Skript's reload messages (colour codes still present, so warnings
/// can be told apart from errors) into problems.
///
/// Skript 2.7+ prints blocks like
/// ```text
/// Line 12: (warp.sk)
///     Can't understand this condition/effect: sennd "hi"
///     Line: sennd "hi"
/// ```
/// and older versions print one line per problem:
/// `Can't understand this condition/effect: sennd "hi" (warp.sk, line 12: sennd "hi"')`.
pub fn parse_problems(raw: &str) -> Vec<ScriptProblem> {
    let mut problems = Vec::new();
    let mut current: Option<ScriptProblem> = None;

    for raw_line in raw.lines() {
        let warning = is_warning(raw_line);
        let line = strip_formatting(raw_line);
        let trimmed = line.trim();
        // Console prefixes such as "[12:00:00 INFO]: " in log output.
        let trimmed = strip_log_prefix(trimmed);

        if let Some(number) = block_header(trimmed) {
            if let Some(problem) = current.take() {
                problems.push(problem);
            }
            current = Some(ScriptProblem {
                line: Some(number),
                message: String::new(),
                code: None,
                severity: if warning {
                    Severity::Warning
                } else {
                    Severity::Error
                },
            });
            continue;
        }

        if let Some(problem) = current.as_mut() {
            if trimmed.is_empty() || trimmed.starts_with("[Skript]") {
                problems.push(current.take().expect("checked above"));
                continue;
            }
            if let Some(code) = trimmed.strip_prefix("Line:") {
                problem.code = Some(code.trim().to_string());
            } else {
                if warning {
                    problem.severity = Severity::Warning;
                }
                if !problem.message.is_empty() {
                    problem.message.push(' ');
                }
                problem.message.push_str(trimmed);
            }
            continue;
        }

        if let Some(problem) = legacy_problem(trimmed, warning) {
            problems.push(problem);
        }
    }
    if let Some(problem) = current {
        problems.push(problem);
    }
    problems.retain(|problem| !problem.message.is_empty());
    problems
}

/// Whether a line is part of a warning. Skript starts warning lines with gold
/// or yellow (`§6` header, `§e` details) and error lines with red, so only the
/// line's first colour counts: the message itself may quote script text with
/// its own colour codes.
fn is_warning(raw_line: &str) -> bool {
    let section = raw_line.find('§');
    let ansi = raw_line.find("\u{1b}[");
    match (section, ansi) {
        (Some(s), a) if a.is_none_or(|a| s < a) => raw_line[s + '§'.len_utf8()..]
            .chars()
            .next()
            .is_some_and(|code| matches!(code.to_ascii_lowercase(), 'e' | '6')),
        (_, Some(a)) => {
            let params = &raw_line[a + 2..];
            let end = params.find('m').unwrap_or(params.len());
            // ANSI yellow / bright yellow: 33 or 93, possibly after "0;".
            params[..end]
                .split(';')
                .any(|part| part == "33" || part == "93")
        }
        _ => false,
    }
}

fn strip_log_prefix(line: &str) -> &str {
    if line.starts_with('[')
        && let Some(end) = line.find("]: ")
        && line[..end].contains(':')
    {
        return line[end + 3..].trim_start();
    }
    line
}

/// `Line 12: (warp.sk)` → 12.
fn block_header(line: &str) -> Option<u32> {
    let rest = line.strip_prefix("Line ")?;
    let (number, tail) = rest.split_once(':')?;
    let tail = tail.trim();
    if !(tail.starts_with('(') && tail.ends_with(')')) {
        return None;
    }
    number.trim().parse().ok()
}

/// `message (warp.sk, line 12: code')` → problem.
fn legacy_problem(line: &str, warning: bool) -> Option<ScriptProblem> {
    let open = line.rfind(" (")?;
    let (message, location) = line.split_at(open);
    let location = location.trim().strip_prefix('(')?.strip_suffix(')')?;
    let (file, rest) = location.split_once(", line ")?;
    if !file.trim().to_ascii_lowercase().ends_with(".sk") {
        return None;
    }
    let (number, code) = match rest.split_once(':') {
        Some((number, code)) => (number, Some(code)),
        None => (rest, None),
    };
    let code = code
        .map(|code| code.trim().trim_end_matches('\'').trim().to_string())
        .filter(|code| !code.is_empty());
    Some(ScriptProblem {
        line: number.trim().parse().ok(),
        message: message.trim().to_string(),
        code,
        severity: if warning || message.to_ascii_lowercase().contains("warning") {
            Severity::Warning
        } else {
            Severity::Error
        },
    })
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64)
}

/// `POST /v0/servers/{id}/skript/reload`
pub async fn reload(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<i64>,
    Json(input): Json<ReloadInput>,
) -> Result<Json<ReloadResponse>, ApiError> {
    let user = current_user(&state.db, &jar).await?;
    let (container, access) = ready_container_access(&state, id, &user).await?;
    require_permission(&access, Permission::ConsoleCommand)?;
    if ServerKind::parse(access.kind()) != ServerKind::Minecraft {
        return Err(bad_request(
            "Skript scripts can only be reloaded on Minecraft servers.",
        ));
    }
    let script = script_name(&input.path).map_err(bad_request)?;
    if state.runtime.state(&container).await.as_deref() != Some("running") {
        return Err(conflict("Start the server to reload scripts."));
    }

    let started = unix_now() - 1;
    let response = state
        .runtime
        .rcon(&container, &format!("skript reload {script}"))
        .await
        .map_err(|error| internal(format!("Could not reach the server: {error}")))?;

    let lower = strip_formatting(&response).to_ascii_lowercase();
    if lower.contains("unknown command") || lower.contains("unknown or incomplete command") {
        return Err(bad_request(
            "Skript is not installed on this server (the skript command is unknown).",
        ));
    }

    let mut raw = response;
    let mut finished = reload_finished(&strip_formatting(&raw), &script);
    // Asynchronous script loading reports after the command returns.
    if !finished {
        let deadline = tokio::time::Instant::now() + LOG_WAIT;
        while tokio::time::Instant::now() < deadline {
            tokio::time::sleep(LOG_POLL).await;
            if let Some(log) = state.runtime.logs_since(&container, started).await
                && reload_finished(&strip_formatting(&log), &script)
            {
                raw = log;
                finished = true;
                break;
            }
        }
    }

    let problems = parse_problems(&raw);
    let mut output = strip_formatting(&raw);
    if output.chars().count() > MAX_OUTPUT_CHARS {
        output = output.chars().take(MAX_OUTPUT_CHARS).collect();
    }
    crate::activity::record(&state.db, id, user.id, "skript_reloaded", Some(&script)).await;

    Ok(Json(ReloadResponse {
        ok: finished && !problems.iter().any(|p| p.severity == Severity::Error),
        finished,
        script,
        problems,
        output,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_script_paths() {
        assert_eq!(
            script_name("plugins/Skript/scripts/warp.sk").unwrap(),
            "warp.sk"
        );
        assert_eq!(
            script_name("/plugins/skript/scripts/shop/items.sk").unwrap(),
            "shop/items.sk"
        );
        for bad in [
            "plugins/Skript/config.sk",
            "plugins/Skript/scripts/warp.txt",
            "plugins/Skript/scripts/",
            "plugins/Skript/scripts/../../server.properties.sk",
            "plugins/Skript/scripts/a\nop me.sk",
            "world/warp.sk",
        ] {
            assert!(script_name(bad).is_err(), "{bad:?}");
        }
    }

    /// Exactly what Skript's english.lang templates produce (legacy colour
    /// codes as Paper sends them to RCON).
    #[test]
    fn parses_modern_error_blocks() {
        let raw = "§7[§6Skript§7] §rReloading §6warp.sk§r...\n\
                   §c§lLine 12:§7 (warp.sk)§r\n\
                   §c    Can't understand this condition/effect: sennd \"hi\"§r\n\
                   §6    Line: §7sennd \"hi\"§r\n\
                   \u{20}§r\n\
                   §6§lLine 20:§7 (warp.sk)§r\n\
                   §e    Local variables in a different event will not work§r\n\
                   §6    Line: §7set {_x} to 1§r\n\
                   \u{20}§r\n\
                   §7[§6Skript§7] §cEncountered §61 §cerror while reloading §6warp.sk§c! §7(§63ms§7)";
        let problems = parse_problems(raw);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert_eq!(problems[0].line, Some(12));
        assert_eq!(
            problems[0].message,
            "Can't understand this condition/effect: sennd \"hi\""
        );
        assert_eq!(problems[0].code.as_deref(), Some("sennd \"hi\""));
        assert_eq!(problems[0].severity, Severity::Error);
        assert_eq!(problems[1].line, Some(20));
        assert_eq!(problems[1].code.as_deref(), Some("set {_x} to 1"));
        assert_eq!(problems[1].severity, Severity::Warning);
        assert!(reload_finished(&strip_formatting(raw), "warp.sk"));
    }

    /// An error that quotes yellow text from the script stays an error.
    #[test]
    fn quoted_colour_codes_do_not_turn_errors_into_warnings() {
        let raw = "§c§lLine 4:§7 (warp.sk)§r\n\
                   §c    Can't understand this condition/effect: sennd \"§eHi\"§r\n\
                   §6    Line: §7sennd \"§eHi\"§r\n\
                   \u{20}§r";
        let problems = parse_problems(raw);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].severity, Severity::Error);
        assert!(is_warning("\u{1b}[0;33m    Unused variable\u{1b}[0m"));
        assert!(!is_warning("\u{1b}[0;31m    Bad effect \u{1b}[0;33m"));
    }

    #[test]
    fn parses_legacy_lines_and_log_prefixes() {
        let raw = "[12:00:01 INFO]: [Skript] Reloading warp.sk...\n\
                   [12:00:01 ERROR]: Can't understand this condition/effect: sennd \"hi\" (warp.sk, line 3: sennd \"hi\"')\n\
                   [12:00:01 INFO]: [Skript] Encountered 1 error while reloading warp.sk!";
        let problems = parse_problems(raw);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].line, Some(3));
        assert_eq!(problems[0].code.as_deref(), Some("sennd \"hi\""));
        assert_eq!(problems[0].severity, Severity::Error);
    }

    #[test]
    fn success_has_no_problems() {
        let raw = "[Skript] Reloading warp.sk...\n[Skript] Successfully reloaded warp.sk. (3ms)";
        assert!(parse_problems(raw).is_empty());
        assert!(reload_finished(raw, "warp.sk"));
        assert!(!reload_finished("[Skript] Reloading warp.sk...", "warp.sk"));
    }
}
