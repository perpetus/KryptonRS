//! Objects and diagnostics for the manifest validator.

use std::collections::BTreeSet;

use super::{Problem, Value};

pub(super) fn at(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.into()
    } else {
        format!("{parent}.{name}")
    }
}

pub(super) struct Fields<'a, 'e> {
    values: &'a [(String, Value)],
    taken: BTreeSet<&'static str>,
    path: &'a str,
    errors: &'e mut Vec<Problem>,
}

impl<'a, 'e> Fields<'a, 'e> {
    pub(super) fn new(value: &'a Value, path: &'a str, errors: &'e mut Vec<Problem>) -> Self {
        let Value::Object(values) = value else {
            Problem::push(errors, path, "Expected an object", "object");
            return Self {
                values: &[],
                taken: BTreeSet::new(),
                path,
                errors,
            };
        };
        let mut names = BTreeSet::new();
        for (key, _) in values {
            if !names.insert(key) {
                Problem::push(errors, &at(path, key), "Duplicate field", "one value");
            }
        }
        Self {
            values,
            taken: BTreeSet::new(),
            path,
            errors,
        }
    }

    pub(super) fn problem(
        &mut self,
        name: &str,
        message: &'static str,
        expected: impl Into<String>,
    ) {
        Problem::push(self.errors, &at(self.path, name), message, expected);
    }

    fn field(&mut self, name: &'static str, required: bool) -> Option<&'a Value> {
        self.taken.insert(name);
        let result = self
            .values
            .iter()
            .find_map(|(key, value)| (key == name).then_some(value));
        if result.is_none() && required {
            self.problem(name, "Missing field", "a value");
        }
        result
    }

    pub(super) fn text(
        &mut self,
        name: &'static str,
        required: bool,
        max: usize,
    ) -> Option<String> {
        match self.field(name, required)? {
            Value::String(text)
                if !text.trim().is_empty()
                    && text.len() <= max
                    && !text.chars().any(char::is_control) =>
            {
                Some(text.clone())
            }
            Value::Object(_)
            | Value::List(_)
            | Value::String(_)
            | Value::Integer(_)
            | Value::Bool(_)
            | Value::Null
            | Value::Number => {
                self.problem(
                    name,
                    "Invalid text",
                    format!("1–{max} bytes of printable text"),
                );
                None
            }
        }
    }

    pub(super) fn integer(&mut self, name: &'static str, required: bool) -> Option<i64> {
        if let Value::Integer(value) = self.field(name, required)? {
            Some(*value)
        } else {
            self.problem(name, "Expected an integer", "integer");
            None
        }
    }

    pub(super) fn choice<T: Copy>(
        &mut self,
        name: &'static str,
        required: bool,
        choices: &[(&str, T)],
    ) -> Option<T> {
        let value = self.field(name, required)?;
        if let Value::String(value) = value
            && let Some((_, choice)) = choices.iter().find(|(key, _)| *key == value)
        {
            return Some(*choice);
        }
        self.problem(
            name,
            "Unknown value",
            choices
                .iter()
                .map(|(key, _)| *key)
                .collect::<Vec<_>>()
                .join(", "),
        );
        None
    }

    pub(super) fn object<T>(
        &mut self,
        name: &'static str,
        read: impl FnOnce(&Value, &str, &mut Vec<Problem>) -> T,
    ) -> Option<T> {
        let value = self.field(name, false)?;
        Some(read(value, &at(self.path, name), self.errors))
    }

    pub(super) fn required<T>(
        &mut self,
        name: &'static str,
        read: impl FnOnce(&Value, &str, &mut Vec<Problem>) -> Option<T>,
    ) -> Option<T> {
        let value = self.field(name, true)?;
        read(value, &at(self.path, name), self.errors)
    }

    pub(super) fn items<T>(
        &mut self,
        name: &'static str,
        max: usize,
        mut read: impl FnMut(&Value, &str, &mut Vec<Problem>) -> Option<T>,
    ) -> Vec<T> {
        let Some(value) = self.field(name, false) else {
            return Vec::new();
        };
        if let Value::List(items) = value {
            if items.len() > max {
                self.problem(name, "Too many entries", format!("at most {max}"));
            }
            let path = at(self.path, name);
            items
                .iter()
                .take(max)
                .enumerate()
                .filter_map(|(index, item)| read(item, &format!("{path}[{index}]"), self.errors))
                .collect()
        } else {
            self.problem(name, "Expected a list", "array");
            Vec::new()
        }
    }

    pub(super) fn finish(self) {
        let permitted = self.taken.into_iter().collect::<Vec<_>>();
        for (key, _) in self.values {
            if !permitted.contains(&key.as_str()) {
                Problem::push(
                    self.errors,
                    &at(self.path, key),
                    "Unknown field",
                    permitted.join(", "),
                );
            }
        }
    }
}
