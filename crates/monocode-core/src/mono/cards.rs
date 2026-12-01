use serde_json::{json, Value};
fn text(v: &Value, key: &str, max: usize) -> Result<String, String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.chars().count() <= max)
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .ok_or_else(|| format!("Provide {key} under {max} characters"))
}
const KINDS: &str = "Card type must be pr, session, choices, habit, decision or ship";
/// owner/name, without anything a shell or URL could misread.
fn repo_name(v: &Value) -> Result<String, String> {
    let repo = text(v, "repo", 140)?;
    if repo.split('/').count() != 2
        || !repo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))
        || repo.starts_with('/')
        || repo.ends_with('/')
    {
        return Err("repo must be owner/name".into());
    }
    Ok(repo)
}
/// The Captain's own card id, kept so it can refer to the card later.
fn card_id(v: &Value) -> Result<Option<String>, String> {
    let Some(id) = v.get("id") else {
        return Ok(None);
    };
    let id = id
        .as_str()
        .map(str::to_owned)
        .or_else(|| id.as_u64().map(|n| n.to_string()))
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 64
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
        .ok_or("id must be 1–64 letters, digits, dots, dashes or underscores")?;
    Ok(Some(id))
}
/// A decision for the user: its context, 2–4 options with an optional
/// detail each, and the one the Captain recommends, by label.
fn decision(v: &Value) -> Result<Value, String> {
    let options = v
        .get("options")
        .and_then(Value::as_array)
        .filter(|o| (2..=4).contains(&o.len()))
        .ok_or("Give 2–4 options")?
        .iter()
        .map(|o| {
            if o.as_object()
                .ok_or("Each option is {label, detail?}")?
                .keys()
                .any(|k| k != "label" && k != "detail")
            {
                return Err("Each option is {label, detail?}".to_string());
            }
            let mut option = json!({"label": text(o, "label", 80)?});
            if o.get("detail").is_some() {
                option["detail"] = json!(text(o, "detail", 280)?);
            }
            Ok(option)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let labels: Vec<&str> = options.iter().filter_map(|o| o["label"].as_str()).collect();
    if (1..labels.len()).any(|i| labels[..i].contains(&labels[i])) {
        return Err("Option labels must differ".into());
    }
    let mut card = json!({
        "type": "decision",
        "title": text(v, "title", 120)?,
        "context": text(v, "context", 2000)?,
        "options": options,
    });
    if v.get("recommended").is_some() {
        let recommended = text(v, "recommended", 80)?;
        if !labels.contains(&recommended.as_str()) {
            return Err("recommended must be one option's label".into());
        }
        card["recommended"] = json!(recommended);
    }
    Ok(card)
}
/// A pull request the Captain wants to ship: owner/name with its number, a
/// GitHub pull request link, or both (the link gives the number).
fn ship(v: &Value) -> Result<Value, String> {
    let repo = repo_name(v)?;
    let number = match v.get("number") {
        Some(n) => Some(
            n.as_u64()
                .filter(|n| *n > 0)
                .ok_or("Provide a positive PR number")?,
        ),
        None => None,
    };
    let url = match v.get("url") {
        Some(_) => {
            let url = text(v, "url", 300)?;
            let prefix = format!("https://github.com/{repo}/pull/");
            let linked = url
                .strip_prefix(&prefix)
                .map(|rest| rest.split(['/', '#', '?']).next().unwrap_or_default())
                .and_then(|n| n.parse::<u64>().ok())
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("url must be {prefix}<number>"))?;
            if number.is_some_and(|n| n != linked) {
                return Err("url and number name different pull requests".into());
            }
            Some((url, linked))
        }
        None => None,
    };
    let number = number
        .or(url.as_ref().map(|(_, n)| *n))
        .ok_or("Provide number or url")?;
    let mut card = json!({
        "type": "ship",
        "title": text(v, "title", 120)?,
        "repo": repo,
        "number": number,
        "summary": text(v, "summary", 1000)?,
    });
    if let Some((url, _)) = url {
        card["url"] = json!(url);
    }
    if v.get("checks").is_some() {
        card["checks"] = json!(text(v, "checks", 160)?);
    }
    Ok(card)
}
pub fn parse(v: &Value) -> Result<Value, String> {
    let kind = v.get("type").and_then(Value::as_str).ok_or(KINDS)?;
    let allowed = match kind {
        "pr" => vec!["repo", "number", "note"],
        "session" => vec!["sessionId", "note"],
        "choices" => vec!["options"],
        "habit" => vec!["name", "instructions", "schedule"],
        "decision" => vec!["id", "title", "context", "options", "recommended"],
        "ship" => vec!["id", "title", "repo", "number", "url", "summary", "checks"],
        _ => return Err(KINDS.into()),
    };
    if v.as_object()
        .ok_or("Provide a card object")?
        .keys()
        .any(|k| k != "type" && !allowed.contains(&k.as_str()))
    {
        return Err(format!("Unexpected {kind} card field"));
    }
    let mut result = match kind {
        "pr" => {
            let number = v
                .get("number")
                .and_then(Value::as_u64)
                .filter(|n| *n > 0)
                .ok_or("Provide a positive PR number")?;
            let repo = v.get("repo").map(|_| repo_name(v)).transpose()?;
            json!({"type":"pr","number":number,"repo":repo})
        }
        "session" => {
            let session = v
                .get("sessionId")
                .and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()))
                .filter(|n| *n > 0)
                .ok_or("Provide sessionId")?;
            json!({"type":"session","sessionId":session})
        }
        "choices" => {
            let options = v
                .get("options")
                .and_then(Value::as_array)
                .filter(|o| !o.is_empty() && o.len() <= 4)
                .ok_or("Choose 1–4 replies")?;
            let options = options
                .iter()
                .map(|o| {
                    o.as_str()
                        .filter(|s| !s.trim().is_empty() && s.chars().count() <= 160)
                        .map(str::to_owned)
                        .ok_or("Replies must contain 1–160 characters")
                })
                .collect::<Result<Vec<_>, _>>()?;
            json!({"type":"choices","options":options})
        }
        "habit" => {
            let schedule: super::habits::Schedule =
                serde_json::from_value(v.get("schedule").cloned().ok_or("Provide schedule")?)
                    .map_err(|e| e.to_string())?;
            schedule.validate()?;
            json!({"type":"habit","name":text(v,"name",80)?,"instructions":text(v,"instructions",4000)?,"schedule":schedule})
        }
        "decision" => decision(v)?,
        "ship" => ship(v)?,
        _ => unreachable!(),
    };
    if let Some(id) = card_id(v)? {
        result["id"] = json!(id);
    }
    if v.get("note").is_some() {
        result["note"] = json!(text(v, "note", 280)?);
    }
    Ok(result)
}
pub fn pull_request(cwd: &str, repo: Option<&str>, number: u64) -> Result<Value, String> {
    let binary = crate::scm::shell::resolve_gui_binary("gh").ok_or("GitHub CLI not found")?;
    let mut cmd = std::process::Command::new(binary);
    cmd.current_dir(cwd).args([
        "pr",
        "view",
        &number.to_string(),
        "--json",
        "title,state,url,isDraft,additions,deletions",
    ]);
    if let Some(repo) = repo {
        cmd.args(["--repo", repo]);
    }
    cmd.env("GH_PROMPT_DISABLED", "1");
    crate::scm::shell::apply_gui_env(&mut cmd);
    crate::process::configure_child(&mut cmd);
    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .chars()
            .take(1000)
            .collect());
    }
    serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cards_validate_fields_and_do_not_accept_arbitrary_links_or_commands() {
        assert!(parse(&json!({"type":"pr","repo":"owner/repo;echo x","number":1})).is_err());
        assert!(parse(&json!({"type":"choices","options":["a"],"command":"rm"})).is_err());
        assert!(parse(&json!({"type":"choices","options":["a","b","c","d","e"]})).is_err());
        assert_eq!(
            parse(&json!({"type":"session","sessionId":"12"})).unwrap()["sessionId"],
            12
        );
        assert!(parse(&json!({"type":"habit","name":"Report","instructions":"Report builds","schedule":{"kind":"daily","time":"09:00"}})).is_ok());
    }
    #[test]
    fn decision_cards_keep_options_and_a_recommended_label() {
        let card = parse(&json!({
            "type":"decision","id":"db-choice","title":"Pick a database",
            "context":"We need  durable storage.",
            "options":[{"label":"SQLite","detail":"Local file"},{"label":"Postgres"}],
            "recommended":"SQLite"
        }))
        .unwrap();
        assert_eq!(card["type"], "decision");
        assert_eq!(card["id"], "db-choice");
        assert_eq!(card["context"], "We need durable storage.");
        assert_eq!(card["options"][0]["detail"], "Local file");
        assert!(card["options"][1].get("detail").is_none());
        assert_eq!(card["recommended"], "SQLite");
        let base = json!({"type":"decision","title":"T","context":"C","options":[{"label":"A"},{"label":"B"}]});
        assert!(parse(&base).is_ok());
        let mut bad = base.clone();
        bad["recommended"] = json!("C");
        assert!(parse(&bad).is_err(), "recommended names an option");
        let mut bad = base.clone();
        bad["options"] = json!([{"label":"A"}]);
        assert!(parse(&bad).is_err(), "one option is no decision");
        let mut bad = base.clone();
        bad["options"] = json!([{"label":"A"},{"label":"A"}]);
        assert!(parse(&bad).is_err(), "labels differ");
        let mut bad = base.clone();
        bad["options"] = json!([{"label":"A","run":"x"},{"label":"B"}]);
        assert!(parse(&bad).is_err(), "options take label and detail only");
        let mut bad = base.clone();
        bad["id"] = json!("../x");
        assert!(parse(&bad).is_err());
        let mut bad = base;
        bad["title"] = json!("");
        assert!(parse(&bad).is_err());
    }
    #[test]
    fn ship_cards_need_a_github_pull_request() {
        let card = parse(&json!({
            "type":"ship","id":"s1","title":"Ship search","repo":"owner/app",
            "number":42,"summary":"Adds search","checks":"12/12 passing"
        }))
        .unwrap();
        assert_eq!(
            card,
            json!({
                "type":"ship","id":"s1","title":"Ship search","repo":"owner/app",
                "number":42,"summary":"Adds search","checks":"12/12 passing"
            })
        );
        let linked = parse(&json!({
            "type":"ship","title":"T","repo":"owner/app",
            "url":"https://github.com/owner/app/pull/7","summary":"S"
        }))
        .unwrap();
        assert_eq!(linked["number"], 7);
        assert_eq!(linked["url"], "https://github.com/owner/app/pull/7");
        for bad in [
            json!({"type":"ship","title":"T","repo":"owner/app","summary":"S"}),
            json!({"type":"ship","title":"T","repo":"owner/app;rm","number":1,"summary":"S"}),
            json!({"type":"ship","title":"T","repo":"owner/app","url":"https://evil.test/owner/app/pull/1","summary":"S"}),
            json!({"type":"ship","title":"T","repo":"owner/app","url":"https://github.com/other/app/pull/1","summary":"S"}),
            json!({"type":"ship","title":"T","repo":"owner/app","number":2,"url":"https://github.com/owner/app/pull/1","summary":"S"}),
            json!({"type":"ship","title":"T","repo":"owner/app","number":1,"summary":"S","command":"x"}),
        ] {
            assert!(parse(&bad).is_err(), "{bad}");
        }
    }
}
