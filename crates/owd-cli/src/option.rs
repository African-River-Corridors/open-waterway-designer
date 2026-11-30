//! `owd option`: list, new, copy, rename, delete, activate and prefer the design's options (spec
//! 0033 section 6, task B4). The command line and the app make options the same way: through the
//! session.

use crate::commands::{Result, destination, from_design, open, say, write};
use owd_format::design::{Session, StageStatus};
use serde_json::json;

/// Open the design, change it with `edit`, save it, and say `done` (the edit's answer).
fn edit(
    doc: &str,
    output: &Option<String>,
    json_mode: bool,
    edit: impl FnOnce(&mut Session) -> core::result::Result<String, owd_format::design::DesignError>,
) -> Result {
    let mut session = open(doc)?;
    let done = edit(&mut session).map_err(from_design)?;
    let dest = destination(doc, output);
    write(&dest, &session.to_text())?;
    say(
        dest == "-",
        json_mode,
        &done,
        json!({"ok": true, "done": done, "active_option": session.active_option(),
               "preferred_option": session.preferred_option()}),
    );
    Ok(())
}

/// The name of the option `option` (its id or name), as the session holds it.
fn name_of(session: &Session, option: &str) -> String {
    session
        .options()
        .into_iter()
        .find(|o| o.id == option || o.name == option)
        .map(|o| o.name)
        .unwrap_or_else(|| option.to_string())
}

/// List the options in file order: id, name, colour, whether active or preferred, and a word for
/// their stages (fresh, stale, not run).
pub fn list(doc: &str, json_mode: bool) -> Result {
    let session = open(doc)?;
    let mut human = Vec::new();
    let mut rows = Vec::new();
    for o in session.options() {
        let st = session.option_status(&o.id).map_err(from_design)?;
        let word = if st.stages.iter().any(|(_, s)| *s == StageStatus::Stale) {
            "stale"
        } else if st.stages.iter().all(|(_, s)| *s == StageStatus::NotRun) {
            "not run"
        } else {
            "fresh"
        };
        let active = o.id == session.active_option();
        let preferred = session.preferred_option() == Some(o.id.as_str());
        let mut line = format!("{}  {}  {}  {word}", o.id, o.name, o.colour);
        if active {
            line.push_str("  active");
        }
        if preferred {
            line.push_str("  preferred");
        }
        human.push(line);
        rows.push(json!({
            "id": o.id, "name": o.name, "colour": o.colour,
            "active": active, "preferred": preferred, "status": word,
        }));
    }
    say(
        false,
        json_mode,
        &human.join("\n"),
        json!({"options": rows}),
    );
    Ok(())
}

/// A new option named `name`, a copy of `from` (its id or name) or of the active option.
pub fn new(
    doc: &str,
    name: &str,
    from: Option<&str>,
    output: &Option<String>,
    json_mode: bool,
) -> Result {
    edit(doc, output, json_mode, |s| {
        let copied = name_of(s, from.unwrap_or(s.active_option()));
        let id = s.new_option(name, from)?;
        Ok(format!("new option {name} ({id}), a copy of {copied}"))
    })
}

pub fn rename(
    doc: &str,
    option: &str,
    name: &str,
    output: &Option<String>,
    json_mode: bool,
) -> Result {
    edit(doc, output, json_mode, |s| {
        let old = name_of(s, option);
        s.rename_option(option, name)?;
        Ok(format!("renamed option {old} to {name}"))
    })
}

pub fn delete(doc: &str, option: &str, output: &Option<String>, json_mode: bool) -> Result {
    edit(doc, output, json_mode, |s| {
        let name = name_of(s, option);
        s.delete_option(option)?;
        Ok(format!("deleted option {name}"))
    })
}

pub fn activate(doc: &str, option: &str, output: &Option<String>, json_mode: bool) -> Result {
    edit(doc, output, json_mode, |s| {
        s.activate_option(option)?;
        Ok(format!("option {} is active", name_of(s, option)))
    })
}

/// Mark `option` as preferred, or none with `None`.
pub fn prefer(doc: &str, option: Option<&str>, output: &Option<String>, json_mode: bool) -> Result {
    edit(doc, output, json_mode, |s| {
        s.prefer_option(option)?;
        Ok(match option {
            Some(o) => format!("option {} is preferred", name_of(s, o)),
            None => "no option is preferred".to_string(),
        })
    })
}
