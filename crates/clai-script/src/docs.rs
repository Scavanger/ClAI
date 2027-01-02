//! Documentation generated from the registry.

use crate::registry::{Default, Func, On, Param, TOPICS, Topic, funcs, suggest};

/// Things to know before writing the first script.
const BASICS: &str = "\
Scripts are written in Luau. A script either succeeds or changes nothing.

Units are metres and degrees. Y is up, +Z is front, +X is right.

    local crate = box(\"crate\", {1, 0.6, 0.6, at = {0, 0.3, 0}})
    crate:faces(\"front\"):tag(\"panel\")
    print(crate:bounds().size)

- Options go into a table. Values without a name belong to the main option, here size.
- Functions of objects and selections need a colon and can be chained.
- A vector is {x, y, z} or vec(x, y, z). Only vec values can be added and multiplied.
- Shapes name their faces, so elements are selected by tag and never by number.
- Tag queries: \"top | front\" either, \"side & !panel\" both conditions, \"side*\" any ending,
  \"!*\" without tags.
- Selections of the same object can be combined: a + b either, a - b without, a * b both.
- Edges between two sides: crate:faces(\"top\"):edges() * crate:faces(\"front\"):edges()
- Other ways to select: crate:edges({sharp = 30}), crate:faces({normal = {0, 1, 0}}),
  crate:verts({y = {0, 0.1}}), crate:faces({near = {0, 0.5, 0}}),
  crate:faces():where(function(f) return f.center.x > 0 and f.size < 0.1 end)
- Edits keep the tags of all faces that were there before. New faces are tagged wall, rim, fill,
  bridge, bevel, cut or inside. Selections stay valid, so steps can be chained:
  crate:faces(\"front\"):inset(0.05):extrude(-0.02)
- Bevel last: crate:edges({sharp = 30}):bevel(0.01)
- Luau needs brackets to index a new table, ({1, 2})[i], and a semicolon before a line that starts
  with a bracket.
";

/// How a function is called and what it returns.
pub fn signature(func: &Func) -> String {
    match func.returns {
        "" => call(func, &[]),
        returns => format!("{} -> {returns}", call(func, &[])),
    }
}

/// A function with its parameters, and `...` in place of the options to leave out.
fn call(func: &Func, left_out: &[Param]) -> String {
    let mut args: Vec<String> = Vec::new();
    for param in func.params {
        args.push(match param.default {
            Default::Required => param.name.to_owned(),
            _ => format!("[{}]", param.name),
        });
    }
    if !func.options.groups.is_empty() {
        let groups = func.options.groups.iter();
        let groups = groups.map(|&group| match group == left_out {
            true => "...".to_owned(),
            false => options(group),
        });
        args.push(format!("{{{}}}", groups.collect::<Vec<_>>().join(", ")));
    }
    format!("{}({})", full_name(func), args.join(", "))
}

/// The name with the kind of value it belongs to, as in `object:bend`.
fn full_name(func: &Func) -> String {
    match func.on {
        On::Global => func.name.to_owned(),
        on => format!("{}:{}", on.noun(), func.name),
    }
}

fn options(params: &[Param]) -> String {
    let options: Vec<String> = params.iter().map(option).collect();
    options.join(", ")
}

fn option(param: &Param) -> String {
    let name = param.name;
    match param.default {
        Default::Required => name.to_owned(),
        Default::Absent => format!("[{name}]"),
        _ => format!("{name}={}", default_text(param)),
    }
}

fn default_text(param: &Param) -> String {
    match param.default {
        Default::Required | Default::Absent => String::new(),
        Default::Num(n) => crate::format::number(n),
        Default::Int(n) => n.to_string(),
        Default::Bool(b) => b.to_string(),
        Default::Text(text) => format!("\"{text}\""),
        Default::Zero2 => "{0, 0}".to_owned(),
        Default::Zero3 => "{0, 0, 0}".to_owned(),
    }
}

fn summary(func: &Func) -> &str {
    first_sentence(func.doc)
}

fn first_sentence(text: &str) -> &str {
    let end = text.find(". ").map_or(text.len(), |at| at + 1);
    &text[..end]
}

/// A summary without the words that the kind of the function already says.
fn brief(summary: &str) -> String {
    let summary = summary.trim_end_matches('.');
    let mut words = ["Creates ", "Returns "].into_iter();
    let rest = words.find_map(|word| summary.strip_prefix(word));
    let mut letters = rest.unwrap_or(summary).chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// The basics, one line for each main function, and the names of the special ones. Agents read it
/// before the first script and carry it through the whole conversation, so nothing is explained
/// twice and the size hardly depends on the number of special functions.
pub fn reference() -> String {
    let mut text = String::from(BASICS);
    text.push_str(
        "\nThe main functions follow. Ask for some by name to see every parameter and an example. \
         Without an arrow they return what is before the colon, or an object if there is none.\n",
    );
    let mut explained: Vec<&Param> = Vec::new();
    let mut left_out: &[Param] = &[];
    for topic in TOPICS.iter().filter(|topic| !topic.is_special) {
        text.push_str(&format!("\n{}: {}\n", topic.name, topic.doc));
        let shared = shared_options(topic);
        if !shared.is_empty() && shared != left_out {
            left_out = shared;
            text.push_str(&format!("  ... stands for {}\n", options(shared)));
        }
        let funcs: Vec<&Func> = topic.funcs.iter().collect();
        for param in common_params(&funcs) {
            // Some names mean something else in each function
            let same = |other: &Param| other.name != param.name || other.doc == param.doc;
            let is_clear = topic.funcs.iter().flat_map(params).all(same);
            if is_clear && !explained.contains(&param) {
                text.push_str(&format!("  {}: {}\n", param.name, param.doc));
                explained.push(param);
            }
        }
        for func in topic.funcs {
            let returns = match func.returns {
                "" => " -> nothing".to_owned(),
                "object" if func.on == On::Global => String::new(),
                own if own == func.on.noun() => String::new(),
                other => format!(" -> {other}"),
            };
            let (call, summary) = (call(func, shared), brief(summary(func)));
            text.push_str(&format!("  {call}{returns} - {summary}\n"));
        }
    }
    text.push_str(
        "\nSpecial topics with more functions. Ask for a topic by name before you use one:\n",
    );
    for topic in TOPICS.iter().filter(|topic| topic.is_special) {
        let (names, doc) = (names_of(topic), first_sentence(topic.doc));
        let doc = doc.trim_end_matches('.');
        text.push_str(&format!("  {} ({names}) - {doc}\n", topic.name));
    }
    text
}

/// The functions of a topic in few words, like `lint, object:bend/twist`.
fn names_of(topic: &Topic) -> String {
    let mut groups: Vec<(On, String)> = Vec::new();
    for func in topic.funcs {
        match groups.iter_mut().find(|(on, _)| *on == func.on) {
            Some((On::Global, names)) => names.push_str(&format!(", {}", func.name)),
            Some((_, names)) => names.push_str(&format!("/{}", func.name)),
            None => groups.push((func.on, full_name(func))),
        }
    }
    groups.sort_by_key(|(on, _)| *on != On::Global);
    let names: Vec<String> = groups.into_iter().map(|(_, names)| names).collect();
    names.join(", ")
}

/// The longest group of options that several functions of a topic have, if it is worth leaving out.
fn shared_options(topic: &Topic) -> &'static [Param] {
    let groups = || topic.funcs.iter().flat_map(|func| func.options.groups);
    groups()
        .filter(|group| group.len() > 2 && groups().filter(|other| other == group).count() > 1)
        .max_by_key(|group| group.len())
        .map_or(&[], |group| *group)
}

/// Help for topics and functions, or a search if the words are not names. The error suggests
/// what exists.
pub fn lookup(query: &str) -> Result<String, String> {
    let words: Vec<&str> = query
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() {
        return Ok(reference());
    }
    let mut texts: Vec<String> = Vec::new();
    let mut found: Vec<&'static Func> = Vec::new();
    if words
        .iter()
        .all(|word| add_entry(word, &mut texts, &mut found))
    {
        if !found.is_empty() {
            texts.push(describe(&found));
        }
        return Ok(texts.join("\n"));
    }
    if let [word] = words[..] {
        let names = TOPICS.iter().map(|t| t.name).chain(funcs().map(|f| f.name));
        if let Some(meant) = suggest(word, names) {
            return Err(format!(
                "nothing found for '{word}', did you mean '{meant}'?"
            ));
        }
    }
    search(&words).ok_or_else(|| {
        let query = words.join(" ");
        format!("nothing found for '{query}', call it without a name for all functions")
    })
}

/// Adds the help for one topic or function. Returns whether it exists.
fn add_entry(word: &str, texts: &mut Vec<String>, found: &mut Vec<&'static Func>) -> bool {
    let word = word.trim_end_matches("()");
    let (owner, name) = word.rsplit_once([':', '.']).unwrap_or(("", word));
    if let Some(source) = word
        .strip_suffix(".luau")
        .and_then(crate::api::parts::source)
    {
        texts.push(source.to_owned());
        return true;
    }
    if name == "basics" {
        texts.push(BASICS.to_owned());
        return true;
    }
    let before = found.len();
    if let Some(topic) = TOPICS.iter().find(|topic| topic.name == name) {
        texts.push(format!("{}\n", topic.doc));
        if !topic.example.is_empty() {
            let example = topic.example.replace('\n', "\n    ");
            texts.push(format!("How they work together:\n    {example}\n"));
        }
        found.extend(topic.funcs);
    } else {
        // With "object:" or "selection:" only this one, any other name may be a variable
        let same = || funcs().filter(|f| f.name == name);
        let is_owner = |f: &&Func| !matches!(f.on, On::Global) && f.on.noun() == owner;
        match same().any(|f| is_owner(&f)) {
            true => found.extend(same().filter(is_owner)),
            false => found.extend(same()),
        }
    }
    found.len() > before
}

const MAX_RESULTS: usize = 10;

/// The functions whose help contains the most of these words.
fn search(words: &[&str]) -> Option<String> {
    let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let mut found: Vec<(usize, &Func)> = funcs()
        .map(|func| {
            let text = describe(&[func]).to_lowercase();
            let count = words.iter().filter(|w| text.contains(w.as_str())).count();
            (count, func)
        })
        .filter(|(count, _)| *count > 0)
        .collect();
    // Keeps the order of the registry among equal ones
    found.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    let best = found.first()?.0;
    let lines = found.iter().take_while(|(count, _)| *count == best);
    let lines = lines.take(MAX_RESULTS);
    let lines = lines.map(|(_, func)| format!("{} - {}\n", signature(func), summary(func)));
    Some(lines.collect())
}

fn params(func: &Func) -> impl Iterator<Item = &'static Param> + use<> {
    func.params.iter().chain(func.options.iter())
}

/// Parameters that mean the same in several of these functions.
fn common_params(funcs: &[&Func]) -> Vec<&'static Param> {
    let mut common: Vec<&Param> = Vec::new();
    for (i, func) in funcs.iter().enumerate() {
        let others = || funcs[..i].iter().flat_map(|other| params(other));
        let repeated = params(func).filter(|&p| !common.contains(&p) && others().any(|o| o == p));
        let repeated: Vec<&Param> = repeated.collect();
        common.extend(repeated);
    }
    common
}

/// Explains functions. Parameters that several of them have in common are explained once.
fn describe(funcs: &[&Func]) -> String {
    let line =
        |param: &Param| format!("  {}: {} - {}\n", param.name, param.kind.label(), param.doc);
    let common = common_params(funcs);
    // Of several meanings of a name, only the most frequent one counts as common
    let uses = |param: &Param| {
        funcs
            .iter()
            .flat_map(|func| params(func))
            .filter(|p| *p == param)
            .count()
    };
    let is_usual = |param: &&&Param| {
        let mut others = common
            .iter()
            .filter(|other| other.name == param.name && *other != *param);
        others.all(|other| uses(other) < uses(param))
    };
    let common: Vec<&Param> = common.iter().filter(is_usual).copied().collect();
    let mut parts: Vec<String> = Vec::new();
    if !common.is_empty() {
        let lines: String = common.iter().map(|param| line(param)).collect();
        parts.push(format!(
            "Parameters, unless a function explains its own:\n{lines}"
        ));
    }
    for func in funcs {
        let own = params(func).filter(|param| !common.contains(param));
        let own: String = own.map(line).collect();
        let example = func.example.replace('\n', "\n    ");
        parts.push(format!(
            "{}\n  {}\n{own}  Example:\n    {example}\n",
            signature(func),
            func.doc
        ));
    }
    parts.join("\n")
}

/// The complete reference as Markdown, stored in `Doc/api.md`.
pub fn markdown() -> String {
    let mut text = String::from(
        "# Script reference\n\n\
         <!-- Generated from the API registry. Update it with: UPDATE_DOCS=1 cargo test -p clai-script -->\n\n\
         ## basics\n\n",
    );
    text.push_str(BASICS);
    for topic in TOPICS {
        text.push_str(&topic_markdown(topic));
    }
    text
}

fn topic_markdown(topic: &Topic) -> String {
    let mut text = format!("\n## {}\n\n{}\n", topic.name, topic.doc);
    if !topic.example.is_empty() {
        text.push_str(&format!("\n```lua\n{}\n```\n", topic.example));
    }
    for func in topic.funcs {
        text.push_str(&format!(
            "\n### {}\n\n```\n{}\n```\n\n{}\n",
            func.name,
            signature(func),
            func.doc
        ));
        let params: Vec<&Param> = params(func).collect();
        if !params.is_empty() {
            text.push_str("\n| Name | Value | Default | Meaning |\n|---|---|---|---|\n");
        }
        for param in params {
            let default = match param.default {
                Default::Required => "required".to_owned(),
                Default::Absent => String::new(),
                _ => format!("`{}`", default_text(param)),
            };
            text.push_str(&format!(
                "| `{}` | {} | {default} | {} |\n",
                param.name,
                param.kind.label(),
                param.doc.replace('|', "\\|")
            ));
        }
        text.push_str(&format!("\n```lua\n{}\n```\n", func.example));
    }
    text
}
