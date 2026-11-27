use super::{Context, Execution};
use crate::error::{ObsxError, Result};
use crate::query::{NoteRecord, evaluate_and, field, load_records, sort_records, unquote};
use serde_json::{Map, Value, json};

pub fn query(context: &Context<'_>, dql: &str) -> Result<Execution> {
    let parsed = parse(dql)?;
    let vault = context.vault()?;
    let mut records = load_records(&vault)?;
    if let Some(source) = &parsed.from {
        if let Some(tag) = source.strip_prefix('#') {
            records.retain(|record| {
                record
                    .tags
                    .iter()
                    .any(|value| value.trim_start_matches('#') == tag)
            });
        } else {
            let folder = unquote(source).trim_matches('/');
            records.retain(|record| record.path.starts_with(&format!("{folder}/")));
        }
    }
    if let Some(expression) = &parsed.filter {
        let mut filtered = Vec::new();
        for record in records {
            if evaluate_and(&record, expression)? {
                filtered.push(record);
            }
        }
        records = filtered;
    }
    if let Some((field_name, descending)) = &parsed.sort {
        sort_records(&mut records, field_name, *descending);
    }
    let total = records.len();
    let limit = parsed.limit.unwrap_or(100).clamp(1, 1000);
    records.truncate(limit);
    let rows = records
        .iter()
        .map(|record| project(record, &parsed))
        .collect::<Vec<_>>();
    Ok(Execution::new(
        "dataview.query",
        json!({
            "kind": parsed.kind,
            "rows": rows,
            "totalMatched": total,
            "returned": rows.len(),
            "limit": limit,
            "subset": ["TABLE", "LIST", "FROM", "WHERE", "AND", "SORT", "LIMIT"],
        }),
    ))
}

#[derive(Debug)]
struct ParsedQuery {
    kind: String,
    fields: Vec<(String, String)>,
    from: Option<String>,
    filter: Option<String>,
    sort: Option<(String, bool)>,
    limit: Option<usize>,
}

fn parse(dql: &str) -> Result<ParsedQuery> {
    let tokens = tokenize(dql)?;
    if tokens.is_empty() {
        return Err(ObsxError::invalid("DQL query cannot be empty"));
    }
    let kind = tokens[0].to_uppercase();
    if kind != "TABLE" && kind != "LIST" {
        return Err(ObsxError::unsupported(
            "Only TABLE and LIST DQL queries are supported",
        ));
    }
    let clauses = ["FROM", "WHERE", "SORT", "LIMIT"];
    let mut positions = Vec::new();
    for clause in clauses {
        if let Some(index) = tokens
            .iter()
            .position(|token| token.eq_ignore_ascii_case(clause))
        {
            positions.push((clause, index));
        }
    }
    positions.sort_by_key(|(_, index)| *index);
    for pair in positions.windows(2) {
        let expected = clauses.iter().position(|v| *v == pair[0].0).unwrap();
        let actual = clauses.iter().position(|v| *v == pair[1].0).unwrap();
        if actual <= expected {
            return Err(ObsxError::invalid(
                "DQL clauses must follow FROM → WHERE → SORT → LIMIT",
            ));
        }
    }
    let first_clause = positions
        .first()
        .map(|(_, index)| *index)
        .unwrap_or(tokens.len());
    let selection = tokens[1..first_clause].join(" ");
    let fields = if kind == "TABLE" && !selection.trim().is_empty() {
        selection
            .split(',')
            .map(|field| {
                let parts = field.split_whitespace().collect::<Vec<_>>();
                match parts.as_slice() {
                    [name] => Ok(((*name).to_string(), (*name).to_string())),
                    [name, alias] => Ok(((*name).to_string(), (*alias).to_string())),
                    [name, as_keyword, alias] if as_keyword.eq_ignore_ascii_case("AS") => {
                        Ok(((*name).to_string(), (*alias).to_string()))
                    }
                    _ => Err(ObsxError::unsupported(format!(
                        "Unsupported TABLE field: {field}"
                    ))),
                }
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        Vec::new()
    };
    let mut from = None;
    let mut filter = None;
    let mut sort = None;
    let mut limit = None;
    for (position, (clause, start)) in positions.iter().enumerate() {
        let end = positions
            .get(position + 1)
            .map(|(_, index)| *index)
            .unwrap_or(tokens.len());
        let body = &tokens[start + 1..end];
        if body.is_empty() {
            return Err(ObsxError::invalid(format!("DQL clause {clause} is empty")));
        }
        match *clause {
            "FROM" if body.len() == 1 => from = Some(body[0].clone()),
            "WHERE" => filter = Some(body.join(" ")),
            "SORT" if body.len() <= 2 => {
                let descending = body.get(1).is_some_and(|v| v.eq_ignore_ascii_case("DESC"));
                if body.get(1).is_some_and(|v| {
                    !v.eq_ignore_ascii_case("DESC") && !v.eq_ignore_ascii_case("ASC")
                }) {
                    return Err(ObsxError::invalid("SORT direction must be ASC or DESC"));
                }
                sort = Some((body[0].clone(), descending));
            }
            "LIMIT" if body.len() == 1 => {
                limit = Some(
                    body[0]
                        .parse()
                        .map_err(|_| ObsxError::invalid("LIMIT must be an integer"))?,
                );
            }
            _ => {
                return Err(ObsxError::unsupported(format!(
                    "Unsupported DQL clause: {clause}"
                )));
            }
        }
    }
    Ok(ParsedQuery {
        kind,
        fields,
        from,
        filter,
        sort,
        limit,
    })
}

fn tokenize(dql: &str) -> Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    for character in dql.chars() {
        match character {
            '\'' | '"' => {
                current.push(character);
                if quote == Some(character) {
                    quote = None;
                } else if quote.is_none() {
                    quote = Some(character);
                }
            }
            _ if character.is_whitespace() && quote.is_none() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(character),
        }
    }
    if quote.is_some() {
        return Err(ObsxError::invalid("Unclosed quote in DQL query"));
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Ok(tokens)
}

fn project(record: &NoteRecord, query: &ParsedQuery) -> Value {
    if query.kind == "LIST" {
        return json!({"path": record.path, "name": record.name});
    }
    let mut row = Map::new();
    row.insert("file.path".into(), json!(record.path));
    if query.fields.is_empty() {
        row.insert("file.name".into(), json!(record.name));
    } else {
        for (name, alias) in &query.fields {
            row.insert(alias.clone(), field(record, name).unwrap_or(Value::Null));
        }
    }
    Value::Object(row)
}
