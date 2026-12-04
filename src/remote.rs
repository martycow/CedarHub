//! Requests an MCP client leaves for the running app: what each one is, how it is stored and
//! how it is put to the user. No UI.
//!
//! The MCP server is its own process and holds neither the bot nor the generators, so it only
//! stores a request in the project database. The running CedarHub asks the user in Telegram,
//! and does the job only after "Do it". Nothing here spends a credit or changes the project.

use serde_json::{Value, json};

use crate::store::TASK_STATUSES;

/// One thing the app can be asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// Sets the status of a task.
    MoveTask { task: String, title: String, status: String },
    /// Copies a project file into `Assets/CedarHub` of the Unity project.
    Export { path: String },
    /// Concept art: an AI provider writes the prompt from the description (and the reference
    /// pictures), then the picture model of Settings draws it.
    Concept { description: String, refs: Vec<String> },
    /// A sound effect from a description.
    Sound { description: String },
    /// Four new pictures in the manner of a project picture.
    Variations { file: String },
}

/// How many pictures `generate_variations` asks for.
pub const VARIATIONS: usize = 4;

impl Job {
    pub fn kind(&self) -> &'static str {
        match self {
            Job::MoveTask { .. } => "move_task",
            Job::Export { .. } => "export_to_unity",
            Job::Concept { .. } => "generate_concept",
            Job::Sound { .. } => "generate_sound",
            Job::Variations { .. } => "generate_variations",
        }
    }

    /// The arguments as stored in the request.
    pub fn args(&self) -> String {
        match self {
            Job::MoveTask { task, title, status } => json!({ "task": task, "title": title, "status": status }),
            Job::Export { path } => json!({ "path": path }),
            Job::Concept { description, refs } => json!({ "description": description, "refs": refs }),
            Job::Sound { description } => json!({ "description": description }),
            Job::Variations { file } => json!({ "file": file }),
        }.to_string()
    }

    /// Reads a stored request back. `None` for a kind this CedarHub does not know or
    /// arguments that do not fit; such a request is dropped, never guessed at.
    pub fn parse(kind: &str, args: &str) -> Option<Job> {
        let v: Value = serde_json::from_str(args).ok()?;
        let text = |key: &str| v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        Some(match kind {
            "move_task" => {
                let status = text("status")?;
                TASK_STATUSES.iter().any(|(id, _)| *id == status).then_some(())?;
                Job::MoveTask { task: text("task")?, title: text("title").unwrap_or_default(), status }
            }
            "export_to_unity" => Job::Export { path: text("path")? },
            "generate_concept" => Job::Concept {
                description: text("description")?,
                refs: v.get("refs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).take(crate::ai::MAX_PICTURES).collect(),
            },
            "generate_sound" => Job::Sound { description: text("description")? },
            "generate_variations" => Job::Variations { file: text("file")? },
            _ => return None,
        })
    }

    /// Whether doing it costs credits or money at a provider.
    pub fn spends(&self) -> bool {
        matches!(self, Job::Concept { .. } | Job::Sound { .. } | Job::Variations { .. })
    }

    /// What the user is asked, in plain words. `costs` names the providers a spending job
    /// reaches (the app knows them from Settings).
    pub fn question(&self, source: &str, costs: &str) -> String {
        let what = match self {
            Job::MoveTask { title, status, .. } => {
                let status = TASK_STATUSES.iter().find(|(id, _)| id == status).map_or(status.as_str(), |(_, name)| name);
                format!("Move the task \"{title}\" to {status}?")
            }
            Job::Export { path } => format!("Copy {path} into Assets/CedarHub of the Unity project? Nothing there is replaced."),
            Job::Concept { description, refs } => {
                let refs = if refs.is_empty() { String::new() } else { format!("\nReference pictures: {}", refs.join(", ")) };
                format!("Generate concept art?\n{}{refs}", cut(description))
            }
            Job::Sound { description } => format!("Generate a sound?\n{}", cut(description)),
            Job::Variations { file } => format!("Generate {VARIATIONS} pictures in the manner of {file}?"),
        };
        let costs = if costs.is_empty() { String::new() } else { format!("\n\n{costs}") };
        format!("{source} asks:\n{what}{costs}")
    }
}

/// A description as shown in a question: long ones are cut, so the question fits a message.
fn cut(text: &str) -> String {
    if text.chars().count() <= 600 { text.to_string() } else { format!("{}...", text.chars().take(600).collect::<String>().trim_end()) }
}

/// What a button under a bot message sends back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    /// The answer to a request: do it or drop it.
    Request { id: String, yes: bool },
    /// What to do with result `index` of a finished job.
    Result { id: String, index: usize, verb: Verb },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Save,
    Retry,
    Discard,
}

impl Press {
    /// The button data: short, since Telegram takes 64 bytes.
    pub fn data(&self) -> String {
        match self {
            Press::Request { id, yes } => format!("req:{id}:{}", if *yes { "yes" } else { "no" }),
            Press::Result { id, index, verb } => format!("res:{id}:{index}:{}", match verb {
                Verb::Save => "save",
                Verb::Retry => "retry",
                Verb::Discard => "discard",
            }),
        }
    }

    pub fn parse(data: &str) -> Option<Press> {
        let parts: Vec<&str> = data.split(':').collect();
        Some(match parts.as_slice() {
            ["req", id, answer @ ("yes" | "no")] => Press::Request { id: id.to_string(), yes: *answer == "yes" },
            ["res", id, index, verb] => Press::Result {
                id: id.to_string(),
                index: index.parse().ok()?,
                verb: match *verb {
                    "save" => Verb::Save,
                    "retry" => Verb::Retry,
                    "discard" => Verb::Discard,
                    _ => return None,
                },
            },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_survives_storage_and_unknown_ones_are_dropped() {
        let jobs = [
            Job::MoveTask { task: "t1".to_string(), title: "Fix the gate".to_string(), status: "doing".to_string() },
            Job::Export { path: "generated/gate.png".to_string() },
            Job::Concept { description: "A gate at night".to_string(), refs: vec!["art/gate.png".to_string()] },
            Job::Sound { description: "Wind".to_string() },
            Job::Variations { file: "art/gate.png".to_string() },
        ];
        for job in &jobs {
            assert_eq!(Job::parse(job.kind(), &job.args()).as_ref(), Some(job));
        }
        assert_eq!(Job::parse("move_task", r#"{"task":"t1","status":"deleted"}"#), None);
        assert_eq!(Job::parse("delete_project", "{}"), None);
        assert_eq!(Job::parse("generate_sound", r#"{"description":"  "}"#), None);
        assert_eq!(Job::parse("generate_sound", "not json"), None);
        assert_eq!((jobs[0].spends(), jobs[1].spends(), jobs[2].spends()), (false, false, true));
        let question = jobs[0].question("Claude Code", "");
        assert_eq!(question, "Claude Code asks:\nMove the task \"Fix the gate\" to Doing?");
        assert!(jobs[2].question("x", "Costs Leonardo credits.").ends_with("Reference pictures: art/gate.png\n\nCosts Leonardo credits."));
    }

    #[test]
    fn button_data_is_short_and_read_back() {
        let id = uuid::Uuid::now_v7().to_string();
        for press in [Press::Request { id: id.clone(), yes: true }, Press::Request { id: id.clone(), yes: false }, Press::Result { id: id.clone(), index: 3, verb: Verb::Retry }, Press::Result { id, index: 0, verb: Verb::Save }] {
            let data = press.data();
            assert!(data.len() <= 64, "{data}");
            assert_eq!(Press::parse(&data), Some(press));
        }
        assert_eq!((Press::parse("req:x:maybe"), Press::parse("res:x:y:save"), Press::parse("rm -rf")), (None, None, None));
    }
}
