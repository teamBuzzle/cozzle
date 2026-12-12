//! Declarative WebMCP: a `<form toolname tooldescription>` becomes a page tool.
//!
//! The page script (`browser_webmcp.js`) only collects each form's controls and their attributes.
//! This module derives the input schema from them the way the browser does and reports the same
//! form issues the browser reports to its audits. Everything it reads is untrusted page data.

use serde_json::{Map, Value, json};

/// Controls read from one form; the page script sends at most this many.
const MAX_CONTROLS: usize = 200;
const MAX_OPTIONS: usize = 200;
/// Default step of time and datetime-local inputs, in milliseconds.
const TIME_STEP_MS: f64 = 60_000.;

/// Agent-facing notes on a form tool result.
pub const NOT_SUBMITTED: &str = "fields filled; the form has no toolautosubmit, so the user reviews and submits it";
pub const SUBMITTED: &str =
    "form submitted; the page may navigate, check it with `cozzle browser snapshot`";

/// One issue the browser reports for a declarative form: severity, code, message.
type Kind = (&'static str, &'static str, &'static str);
const MISSING_TOOL_NAME: Kind = (
    "error",
    "missing-tool-name",
    "Form level `toolname` attribute is missing. Add it to define the tool name.",
);
const MISSING_TOOL_DESCRIPTION: Kind = (
    "error",
    "missing-tool-description",
    "Form level `tooldescription` attribute is missing. Add it to describe the tool for AI agents.",
);
const REQUIRED_PARAM_MISSING_NAME: Kind = (
    "error",
    "required-param-missing-name",
    "Missing `name` attribute for a required field. Add it to define the parameter name.",
);
const PARAM_MISSING_NAME: Kind = (
    "warning",
    "param-missing-name",
    "Missing `name` attribute for an optional field. Add it to define the parameter name.",
);
const PARAM_MISSING_DESCRIPTION: Kind = (
    "warning",
    "param-missing-description",
    "Add a description to make this form more accessible for AI agents.",
);

fn issue((severity, code, message): Kind, element: &Value, tool: Option<&str>) -> Value {
    let mut out = json!({ "severity": severity, "code": code, "message": message, "element": element });
    if let Some(tool) = tool {
        out["tool"] = json!(tool);
    }
    out
}

/// The tool a form declares (name, title, description, inputSchema, autosubmit), or `None` when it
/// declares none. Issues found on the way go to `issues`. The caller checks the name rules.
pub fn tool(form: &Value, issues: &mut Vec<Value>) -> Option<Value> {
    let name = form["name"].as_str();
    let description = form["description"].as_str();
    let (Some(name), Some(description)) = (name, description) else {
        // The browser reports a form only when it has one of the two attributes.
        if name.is_some() || description.is_some() {
            let kind = if name.is_none_or(str::is_empty) {
                MISSING_TOOL_NAME
            } else {
                MISSING_TOOL_DESCRIPTION
            };
            issues.push(issue(kind, &form["element"], None));
        }
        return None;
    };
    Some(json!({
        "name": name,
        "title": form["title"].as_str().unwrap_or_default(),
        "description": description,
        "inputSchema": input_schema(form, name, issues),
        "autosubmit": form["autosubmit"] == true,
    }))
}

/// Groups the controls by name in document order: each name is one property.
fn input_schema(form: &Value, tool: &str, issues: &mut Vec<Value>) -> Value {
    let fieldsets = form["fieldsets"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut groups: Vec<(&str, Vec<&Value>)> = Vec::new();
    for control in form["controls"].as_array().into_iter().flatten().take(MAX_CONTROLS) {
        let name = control["name"].as_str().unwrap_or_default().trim();
        match groups.iter_mut().find(|(n, _)| *n == name) {
            Some((_, group)) => group.push(control),
            None => groups.push((name, vec![control])),
        }
    }
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (name, group) in &groups {
        if name.is_empty() {
            // A nameless control the browser could describe cannot become a parameter.
            for control in group {
                if param(&[*control], fieldsets, tool, issues).is_some() {
                    let kind = if control["required"] == true {
                        REQUIRED_PARAM_MISSING_NAME
                    } else {
                        PARAM_MISSING_NAME
                    };
                    issues.push(issue(kind, &control["element"], Some(tool)));
                }
            }
            continue;
        }
        let Some((schema, is_required)) = param(group, fieldsets, tool, issues) else {
            continue;
        };
        if !schema.contains_key("description") {
            issues.push(issue(PARAM_MISSING_DESCRIPTION, &group[0]["element"], Some(tool)));
        }
        properties.insert((*name).to_owned(), Value::Object(schema));
        if is_required {
            required.push(json!(name));
        }
    }
    json!({ "type": "object", "properties": properties, "required": required })
}

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Text,
    Date,
    DatetimeLocal,
    Month,
    Week,
    Time,
    Number,
    Select,
    Range,
    Checkbox,
    Radio,
    Color,
}

fn control(c: &Value) -> Option<Control> {
    let has_description = c["paramDescription"].as_str().is_some_and(|d| !d.is_empty());
    match (c["tag"].as_str()?, c["type"].as_str().unwrap_or_default()) {
        ("textarea", _) => Some(Control::Text),
        ("select", _) => Some(Control::Select),
        ("input", "text" | "email" | "search" | "tel" | "url" | "password") => Some(Control::Text),
        // A hidden field is a parameter only when the page describes it.
        ("input", "hidden") if has_description => Some(Control::Text),
        ("input", "date") => Some(Control::Date),
        ("input", "datetime-local") => Some(Control::DatetimeLocal),
        ("input", "month") => Some(Control::Month),
        ("input", "week") => Some(Control::Week),
        ("input", "time") => Some(Control::Time),
        ("input", "number") => Some(Control::Number),
        ("input", "range") => Some(Control::Range),
        ("input", "checkbox") => Some(Control::Checkbox),
        ("input", "radio") => Some(Control::Radio),
        ("input", "color") => Some(Control::Color),
        _ => None,
    }
}

/// Several controls share a name only as a checkbox list or a radio group.
fn group_control(group: &[&Value]) -> Option<Control> {
    if let [one] = group {
        return control(one);
    }
    [Control::Checkbox, Control::Radio]
        .into_iter()
        .find(|kind| group.iter().all(|c| control(c) == Some(*kind)))
}

/// The schema of one parameter and whether it is required, or `None` for controls the browser
/// does not turn into parameters.
fn param(
    group: &[&Value],
    fieldsets: &[Value],
    tool: &str,
    issues: &mut Vec<Value>,
) -> Option<(Map<String, Value>, bool)> {
    let kind = group_control(group)?;
    let first = group[0];
    let mut schema = Map::new();
    let mut set = |key: &str, value: Value| {
        schema.insert(key.to_owned(), value);
    };
    let mut required = first["required"] == true;
    let mut extra = None;
    match kind {
        Control::Text => set("type", json!("string")),
        Control::Date => {
            set("type", json!("string"));
            set("format", json!("date"));
            extra = Some("Dates MUST be provided in 'YYYY-MM-DD' format.");
        }
        // The browser puts these patterns in `format`, so agents see the same.
        Control::DatetimeLocal => {
            set("type", json!("string"));
            let date = "[0-9]{4}-(0[1-9]|1[0-2])-[0-9]{2}T([01][0-9]|2[0-3]):[0-5][0-9]";
            set("format", json!(format!("^{date}{}$", seconds(first))));
        }
        Control::Time => {
            set("type", json!("string"));
            set("format", json!(format!("^([01][0-9]|2[0-3]):[0-5][0-9]{}$", seconds(first))));
        }
        Control::Month => {
            set("type", json!("string"));
            set("format", json!("^[0-9]{4}-(0[1-9]|1[0-2])$"));
        }
        Control::Week => {
            set("type", json!("string"));
            set("format", json!("^[0-9]{4}-W(0[1-9]|[1-4][0-9]|5[0-3])$"));
        }
        Control::Color => {
            set("type", json!("string"));
            set("format", json!("^#[0-9a-zA-Z]{6}$"));
        }
        Control::Number => {
            set("type", json!("number"));
            if let Some(min) = html_number(&first["min"]) {
                set("minimum", number(min));
            }
            if let Some(max) = html_number(&first["max"]) {
                set("maximum", number(max));
            }
            if let Some(step) = multiple_of(first) {
                set("multipleOf", number(step));
            }
        }
        Control::Range => {
            set("type", json!("number"));
            let min = html_number(&first["min"]).unwrap_or(0.);
            let max = html_number(&first["max"]).unwrap_or(100.).max(min);
            set("minimum", number(min));
            set("maximum", number(max));
            if let Some(step) = multiple_of(first) {
                set("multipleOf", number(step));
            }
        }
        Control::Select => {
            let options: Vec<&Value> =
                first["options"].as_array().into_iter().flatten().take(MAX_OPTIONS).collect();
            let any_of: Vec<Value> = options
                .iter()
                .map(|o| json!({ "type": "string", "const": o["value"], "title": o["text"] }))
                .collect();
            let values: Vec<&Value> = options.iter().map(|o| &o["value"]).collect();
            let choices = json!({ "type": "string", "anyOf": any_of, "enum": values });
            if first["multiple"] == true {
                set("type", json!("array"));
                set("items", choices);
                set("uniqueItems", json!(true));
            } else {
                for (key, value) in choices.as_object().into_iter().flatten() {
                    set(key, value.clone());
                }
            }
        }
        Control::Checkbox if group.len() == 1 => set("type", json!("boolean")),
        Control::Checkbox | Control::Radio => {
            let (any_of, values) = choices(group);
            required = group.iter().any(|c| c["required"] == true);
            let choices = json!({ "type": "string", "anyOf": any_of, "enum": values });
            if kind == Control::Radio {
                for (key, value) in choices.as_object().into_iter().flatten() {
                    set(key, value.clone());
                }
            } else {
                set("type", json!("array"));
                set("items", choices);
                set("uniqueItems", json!(true));
            }
        }
    }
    if matches!(kind, Control::Text | Control::Number) {
        add_pattern(first, &mut schema, tool, issues);
    }
    let description = match (description(group, fieldsets), extra) {
        (Some(text), Some(extra)) => Some(format!("{text} ({extra})")),
        (text, extra) => text.or(extra.map(str::to_owned)),
    };
    if let Some(text) = description {
        schema.insert("description".into(), json!(text));
    }
    Some((schema, required))
}

/// `anyOf` entries and `enum` values of a checkbox list or radio group, in document order.
fn choices(group: &[&Value]) -> (Vec<Value>, Vec<Value>) {
    group
        .iter()
        .map(|c| {
            // An input without a value attribute submits "on".
            let value = c["value"].as_str().unwrap_or("on");
            let mut choice = json!({ "type": "string", "const": value });
            if let Some(label) = c["label"].as_str().filter(|l| !l.is_empty()) {
                choice["title"] = json!(label);
            }
            (choice, json!(value))
        })
        .unzip()
}

/// The optional seconds part of a time pattern, by the control's step: fractions under a second,
/// seconds under a minute, none otherwise.
fn seconds(c: &Value) -> &'static str {
    let step_ms = match c["step"].as_str() {
        Some(step) if !step.eq_ignore_ascii_case("any") => html_number(&json!(step))
            .filter(|s| *s > 0.)
            .map_or(TIME_STEP_MS, |s| s * 1000.),
        _ => TIME_STEP_MS,
    };
    if step_ms < 1000. {
        "(:[0-5][0-9](\\.[0-9]{1,3})?)?"
    } else if step_ms < 60_000. {
        "(:[0-5][0-9])?"
    } else {
        ""
    }
}

/// The step as `multipleOf`, only when the step base (min, else value, else 0) is a multiple of it.
/// `step="any"` has no step.
fn multiple_of(c: &Value) -> Option<f64> {
    let step = match c["step"].as_str() {
        Some(step) if step.eq_ignore_ascii_case("any") => return None,
        Some(step) => html_number(&json!(step)).filter(|s| *s > 0.).unwrap_or(1.),
        None => 1.,
    };
    let base = html_number(&c["min"]).or_else(|| html_number(&c["value"])).unwrap_or(0.);
    let ratio = base / step;
    ((ratio - ratio.round()).abs() < 1e-9).then_some(step)
}

/// An attribute value that is a valid HTML floating-point number.
fn html_number(value: &Value) -> Option<f64> {
    let text = value.as_str()?;
    let starts_well = text.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.');
    if !starts_well || text.ends_with('.') {
        return None;
    }
    text.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Whole numbers as JSON integers, as the browser writes them.
fn number(n: f64) -> Value {
    const SAFE: f64 = 9_007_199_254_740_992.;
    if n.fract() == 0. && n.abs() < SAFE {
        json!(n as i64)
    } else {
        json!(n)
    }
}

/// The `pattern` attribute of an input, when it compiles. One that does not is reported.
fn add_pattern(c: &Value, schema: &mut Map<String, Value>, tool: &str, issues: &mut Vec<Value>) {
    let Some(pattern) = c["pattern"].as_str() else {
        return;
    };
    if let Some(error) = c["patternError"].as_str() {
        let message =
            format!("Pattern attribute value {pattern} is not a valid regular expression: {error}");
        issues.push(json!({
            "severity": "error",
            "code": "invalid-pattern",
            "message": message,
            "element": c["element"],
            "tool": tool,
        }));
        return;
    }
    schema.insert("pattern".into(), json!(pattern));
}

/// One control: `toolparamdescription`, else its label text, else `aria-description`.
/// A checkbox list or radio group: `toolparamdescription` of the nearest fieldset around them all.
fn description(group: &[&Value], fieldsets: &[Value]) -> Option<String> {
    let non_empty = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    if let [one] = group {
        return non_empty(&one["paramDescription"])
            .or_else(|| non_empty(&one["label"]))
            .or_else(|| non_empty(&one["ariaDescription"]));
    }
    let chain = |c: &Value| -> Vec<u64> {
        c["fieldsets"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect()
    };
    let rest: Vec<Vec<u64>> = group[1..].iter().map(|c| chain(c)).collect();
    let nearest = chain(group[0]).into_iter().find(|f| rest.iter().all(|r| r.contains(f)))?;
    non_empty(fieldsets.get(usize::try_from(nearest).ok()?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(kind: &str, name: &str) -> Value {
        json!({ "tag": "input", "type": kind, "name": name, "element": format!("input[name=\"{name}\"]") })
    }

    fn form(controls: Vec<Value>) -> Value {
        json!({ "name": "t", "description": "d", "element": "form", "controls": controls, "fieldsets": [] })
    }

    fn derive(controls: Vec<Value>) -> (Value, Vec<Value>) {
        let mut issues = Vec::new();
        let tool = tool(&form(controls), &mut issues).expect("both attributes present");
        (tool["inputSchema"].clone(), issues)
    }

    fn codes(issues: &[Value]) -> Vec<&str> {
        issues.iter().map(|i| i["code"].as_str().unwrap()).collect()
    }

    #[test]
    fn matches_the_documented_support_form() {
        // The example from the declarative API docs: labels not tied to the inputs, a described
        // select, and an unnamed submit button.
        let mut select = json!({ "tag": "select", "type": "select-one", "name": "select", "required": true,
            "paramDescription": "Determines what team this request is routed to.",
            "options": [
                { "value": "Customer happiness team", "text": "Return my purchase." },
                { "value": "Distribution team", "text": "Check where my package is." },
            ] });
        select["element"] = json!("select");
        let button = json!({ "tag": "button", "type": "submit", "name": "", "element": "button" });
        let (schema, issues) =
            derive(vec![input("text", "firstName"), input("text", "lastName"), select, button]);
        assert_eq!(
            schema,
            json!({
                "type": "object",
                "properties": {
                    "firstName": { "type": "string" },
                    "lastName": { "type": "string" },
                    "select": {
                        "type": "string",
                        "anyOf": [
                            { "type": "string", "const": "Customer happiness team", "title": "Return my purchase." },
                            { "type": "string", "const": "Distribution team", "title": "Check where my package is." },
                        ],
                        "enum": ["Customer happiness team", "Distribution team"],
                        "description": "Determines what team this request is routed to.",
                    },
                },
                "required": ["select"],
            })
        );
        // The two undescribed text fields warn; the button is not a parameter.
        assert_eq!(codes(&issues), ["param-missing-description"; 2]);
        assert!(issues.iter().all(|i| i["severity"] == "warning" && i["tool"] == "t"));
    }

    #[test]
    fn derives_each_control_type() {
        let mut number = input("number", "n");
        number["min"] = json!("2");
        number["max"] = json!("10");
        number["step"] = json!("2");
        let mut odd_base = input("number", "odd");
        odd_base["min"] = json!("1");
        odd_base["step"] = json!("2");
        let mut range = input("range", "r");
        range["max"] = json!("-5");
        let mut any = input("range", "any");
        any["step"] = json!("ANY");
        let mut time = input("time", "at");
        time["step"] = json!("1");
        let mut date = input("date", "day");
        date["label"] = json!("Day");
        let mut hidden = input("hidden", "secret");
        hidden["paramDescription"] = json!("Kept");
        let (schema, _) = derive(vec![
            number,
            odd_base,
            range,
            any,
            time,
            date,
            input("date", "plain"),
            input("hidden", "skipped"),
            hidden,
            input("color", "c"),
            input("file", "f"),
            input("checkbox", "agree"),
        ]);
        let p = &schema["properties"];
        assert_eq!(p["n"], json!({ "type": "number", "minimum": 2, "maximum": 10, "multipleOf": 2 }));
        // A step base that is not a multiple of the step gives no multipleOf.
        assert_eq!(p["odd"], json!({ "type": "number", "minimum": 1 }));
        // A range maximum below its minimum is the minimum.
        assert_eq!(p["r"], json!({ "type": "number", "minimum": 0, "maximum": 0, "multipleOf": 1 }));
        assert!(p["any"].get("multipleOf").is_none());
        assert_eq!(p["at"]["format"], "^([01][0-9]|2[0-3]):[0-5][0-9](:[0-5][0-9])?$");
        assert_eq!(p["day"]["description"], "Day (Dates MUST be provided in 'YYYY-MM-DD' format.)");
        assert_eq!(p["plain"]["description"], "Dates MUST be provided in 'YYYY-MM-DD' format.");
        assert!(p.get("skipped").is_none() && p.get("f").is_none());
        assert_eq!(p["secret"], json!({ "type": "string", "description": "Kept" }));
        assert_eq!(p["c"]["format"], "^#[0-9a-zA-Z]{6}$");
        assert_eq!(p["agree"], json!({ "type": "boolean" }));
    }

    #[test]
    fn groups_checkboxes_and_radios() {
        let choice = |kind: &str, value: &str, label: Option<&str>, required: bool| {
            let mut c = input(kind, "g");
            c["value"] = json!(value);
            c["label"] = json!(label);
            c["required"] = json!(required);
            c["fieldsets"] = json!([1, 0]);
            c
        };
        let mut f = form(vec![
            choice("radio", "s", Some("Small"), false),
            choice("radio", "l", None, true),
        ]);
        f["fieldsets"] = json!(["Outer", "Size"]);
        let mut issues = Vec::new();
        let schema = &tool(&f, &mut issues).unwrap()["inputSchema"];
        assert_eq!(
            schema["properties"]["g"],
            json!({
                "type": "string",
                "anyOf": [{ "type": "string", "const": "s", "title": "Small" }, { "type": "string", "const": "l" }],
                "enum": ["s", "l"],
                "description": "Size",
            })
        );
        assert_eq!(schema["required"], json!(["g"]));
        assert!(issues.is_empty());

        let mut boxes = form(vec![
            choice("checkbox", "a", None, false),
            choice("checkbox", "b", None, false),
        ]);
        boxes["controls"][1]["fieldsets"] = json!([0]);
        boxes["fieldsets"] = json!(["", "Size"]);
        let mut issues = Vec::new();
        let schema = &tool(&boxes, &mut issues).unwrap()["inputSchema"];
        assert_eq!(schema["properties"]["g"]["type"], "array");
        assert_eq!(schema["properties"]["g"]["uniqueItems"], true);
        assert_eq!(schema["properties"]["g"]["items"]["enum"], json!(["a", "b"]));
        // The nearest common fieldset has no description.
        assert_eq!(codes(&issues), ["param-missing-description"]);

        // Mixed controls under one name are not a parameter.
        let (schema, _) = derive(vec![input("text", "x"), input("checkbox", "x")]);
        assert_eq!(schema["properties"], json!({}));
    }

    #[test]
    fn reports_form_issues_like_the_browser() {
        let mut issues = Vec::new();
        let no_description = json!({ "name": "t", "element": "form#a" });
        assert!(tool(&no_description, &mut issues).is_none());
        let empty_name = json!({ "name": "", "element": "form#b" });
        assert!(tool(&empty_name, &mut issues).is_none());
        let only_description = json!({ "description": "d", "element": "form#c" });
        assert!(tool(&only_description, &mut issues).is_none());
        // A form with neither attribute is no tool and no issue.
        assert!(tool(&json!({ "element": "form#d" }), &mut issues).is_none());
        assert_eq!(
            codes(&issues),
            ["missing-tool-description", "missing-tool-name", "missing-tool-name"]
        );
        assert!(issues.iter().all(|i| i["severity"] == "error"));

        let mut required = input("text", "");
        required["required"] = json!(true);
        let mut bad = input("text", "code");
        bad["pattern"] = json!("[");
        bad["patternError"] = json!("missing ]");
        bad["label"] = json!("Code");
        let mut good = input("text", "zip");
        good["pattern"] = json!("[0-9]{5}");
        good["ariaDescription"] = json!("Postal code");
        let (schema, issues) =
            derive(vec![required, input("email", " "), input("submit", ""), bad, good]);
        assert_eq!(
            codes(&issues),
            ["required-param-missing-name", "param-missing-name", "invalid-pattern"]
        );
        assert_eq!(issues[0]["severity"], "error");
        assert_eq!(issues[1]["severity"], "warning");
        assert!(issues[2]["message"].as_str().unwrap().contains("missing ]"));
        // An invalid pattern is left out; a valid one is kept.
        assert_eq!(schema["properties"]["code"], json!({ "type": "string", "description": "Code" }));
        assert_eq!(schema["properties"]["zip"]["pattern"], "[0-9]{5}");
        assert_eq!(schema["properties"]["zip"]["description"], "Postal code");
    }
}
