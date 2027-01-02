//! Validation for action lists, rules, and shortcuts.

use crate::{
    command::HookPolicy,
    plugin::{
        actions::{
            ACTIONS, Action, ActionSpec, CONDITIONS, Condition, Rule, RuleEffect, TARGETS, Target,
            When, observable_names,
        },
        events::EVENTS,
    },
};

use super::{MAX_ITEMS, Problem, Shortcut, Value, fields::Fields};

pub(super) fn find_action(name: &str) -> Option<&'static ActionSpec> {
    ACTIONS
        .iter()
        .find(|spec| spec.command.policy == HookPolicy::Interceptable && spec.command.name == name)
}

fn action_names() -> String {
    ACTIONS
        .iter()
        .map(|entry| entry.command.name)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn parse_action(value: &Value, path: &str, errors: &mut Vec<Problem>) -> Option<Action> {
    let mut fields = Fields::new(value, path, errors);
    let command = fields
        .text("command", true, 40)
        .and_then(|name| find_action(&name));
    if command.is_none() {
        fields.problem("command", "Command unavailable to plugins", action_names());
    }
    let target = fields.choice("target", false, &TARGETS);
    if command.is_some_and(|command| !command.target) && target.is_some() {
        fields.problem("target", "Command takes no target", "omit target");
    }
    fields.finish();
    command.map(|spec| (spec.make)(target.unwrap_or(Target::Active)))
}

pub(super) fn parse_commands(
    value: &Value,
    path: &str,
    errors: &mut Vec<Problem>,
) -> Option<(String, Vec<Action>)> {
    let mut fields = Fields::new(value, path, errors);
    let name = fields.text("name", true, 40);
    let run = fields.items("run", MAX_ITEMS, parse_action);
    if run.is_empty() {
        fields.problem(
            "run",
            "Command has no actions",
            "one or more allowed commands",
        );
    }
    fields.finish();
    name.map(|name| (name, run))
}

pub(super) fn parse_rule(value: &Value, path: &str, errors: &mut Vec<Problem>) -> Option<Rule> {
    let mut fields = Fields::new(value, path, errors);
    let before = fields.text("before", false, 40).and_then(|name| {
        let spec = find_action(&name);
        if spec.is_none() {
            fields.problem("before", "Command cannot be intercepted", action_names());
        }
        spec.map(|spec| When::Before(spec.command.name))
    });
    let finished = fields.text("finished", false, 40).and_then(|name| {
        let stable = observable_names().find(|command| *command == name);
        if stable.is_none() {
            fields.problem(
                "finished",
                "Command cannot be observed here",
                observable_names().collect::<Vec<_>>().join(", "),
            );
        }
        stable.map(When::Finished)
    });
    let state = fields
        .choice(
            "event",
            false,
            &EVENTS.map(|(name, event, _)| (name, event)),
        )
        .map(When::Changed);
    let condition = fields
        .choice("condition", false, &CONDITIONS)
        .unwrap_or(Condition::Always);
    let run = fields.items("run", MAX_ITEMS, parse_action);
    let change = fields.object("change", parse_action).flatten();
    let cancel = fields.choice("decision", false, &[("cancel", ())]);
    let triggers = [before, finished, state];
    let when = triggers.into_iter().flatten().next();
    if triggers.into_iter().flatten().count() != 1 {
        fields.problem(
            "before",
            "A rule needs one trigger",
            "before, finished or event",
        );
    }
    let effect = match (run.is_empty(), change, cancel, before.is_some()) {
        (false, None, None, _) => Some(RuleEffect::Run(run)),
        (true, Some(change), None, true) => Some(RuleEffect::Change(change)),
        (true, None, Some(()), true) => Some(RuleEffect::Cancel),
        _ => {
            fields.problem(
                "run",
                "Invalid rule effect",
                "run, or for before rules change or decision: cancel",
            );
            None
        }
    };
    fields.finish();
    when.zip(effect).map(|(when, effect)| Rule {
        when,
        condition,
        effect,
    })
}

pub(super) fn parse_shortcut(
    value: &Value,
    path: &str,
    errors: &mut Vec<Problem>,
) -> Option<Shortcut> {
    let mut fields = Fields::new(value, path, errors);
    let key = fields.text("key", true, 32).and_then(|key| {
        let suffix = key.strip_prefix("ctrl-alt-").or_else(|| key.strip_prefix("ctrl-shift-alt-"));
        if suffix.is_some_and(|key| key.len() == 1 && key.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()))
            && key != "ctrl-shift-alt-r"
        {
            Some(key)
        } else {
            fields.problem("key", "Unsupported or reserved key chord", "ctrl-alt-<letter or digit> or ctrl-shift-alt-<letter or digit>, except ctrl-shift-alt-r");
            None
        }
    });
    let command = fields.text("command", true, 40);
    fields.finish();
    key.zip(command)
        .map(|(key, command)| Shortcut { key, command })
}
