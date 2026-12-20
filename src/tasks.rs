use serde_json::{json, Value};
type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Некорректная команда Google Tasks.";
pub fn enc(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char)
        } else {
            write!(out, "%{b:02X}").unwrap()
        }
    }
    out
}
fn decode(s: &str) -> Result<String> {
    let mut out = vec![];
    let mut it = s.bytes();
    while let Some(b) = it.next() {
        out.push(match b {
            b'%' => {
                let hex = |c: u8| (c as char).to_digit(16).ok_or(INVALID);
                (16 * hex(it.next().ok_or(INVALID)?)? + hex(it.next().ok_or(INVALID)?)?) as u8
            }
            b'+' => b' ',
            _ => b,
        })
    }
    String::from_utf8(out).map_err(|_| INVALID)
}
pub fn callback(line: &str, state: &str) -> Result<String> {
    let query = line
        .strip_prefix("GET /?")
        .and_then(|v| v.split_once(' '))
        .ok_or(INVALID)?
        .0;
    let mut params = std::collections::BTreeMap::new();
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').ok_or(INVALID)?;
        if params.insert(k, v).is_some() {
            return Err(INVALID);
        }
    }
    if params.get("state") != Some(&state) || params.contains_key("error") {
        return Err(INVALID);
    }
    decode(
        params
            .get("code")
            .filter(|c| !c.is_empty())
            .ok_or(INVALID)?,
    )
}
fn id(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() < 1024
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_=:@".contains(&b))
        })
        .ok_or(INVALID)
}
fn due(s: &str) -> Result<Value> {
    if s.is_empty() {
        return Ok(Value::Null);
    }
    let fields: Vec<_> = s.split('-').collect();
    if fields.iter().map(|x| x.len()).collect::<Vec<_>>() != [4, 2, 2]
        || !s.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    {
        return Err(INVALID);
    }
    let parse = |i: usize| fields[i].parse::<u32>().map_err(|_| INVALID);
    let (y, m, d) = (parse(0)?, parse(1)?, parse(2)?);
    let days = match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    if y == 0 || d == 0 || d > days {
        return Err(INVALID);
    }
    Ok(json!(format!("{s}T00:00:00Z")))
}
type Net<'a> = dyn FnMut(&str, &str, Option<Value>) -> Result<Value> + 'a;
fn pages(path: &str, net: &mut Net) -> Result<Vec<Value>> {
    let mut url = path.to_string();
    let mut result = Vec::new();
    for _ in 0..30 {
        let mut data = net("GET", &url, None)?;
        if let Some(items) = data["items"].as_array_mut() {
            result.append(items)
        }
        let Some(next) = data["nextPageToken"].as_str().filter(|s| !s.is_empty()) else {
            return Ok(result);
        };
        url = format!("{path}&pageToken={}", enc(next));
    }
    Err("Слишком много задач. Попробуйте другой список.")
}
fn write(cmd: &Value, op: &str, net: &mut Net) -> Result<()> {
    let path = format!("/lists/{}/tasks", id(&cmd["list"])?);
    let path = if op == "add" {
        path
    } else {
        format!("{path}/{}", id(&cmd["id"])?)
    };
    let (verb, body) = match op {
        "add" | "edit" => {
            let title = cmd["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.chars().count() <= 1024)
                .ok_or(INVALID)?;
            let mut body = json!({"title":title});
            let date = due(cmd["due"].as_str().unwrap_or(""))?;
            if !date.is_null() || op == "edit" {
                body["due"] = date;
            }
            (if op == "add" { "POST" } else { "PATCH" }, Some(body))
        }
        "complete" => (
            "PATCH",
            Some(if cmd["done"].as_bool().ok_or(INVALID)? {
                json!({"status":"completed"})
            } else {
                json!({"status":"needsAction","completed":null})
            }),
        ),
        "delete" => ("DELETE", None),
        _ => return Err(INVALID),
    };
    net(verb, &path, body)?;
    Ok(())
}
pub fn run(
    cmd: &Value,
    mut net: impl FnMut(&str, &str, Option<Value>) -> Result<Value>,
) -> Result<Value> {
    let op = cmd["op"].as_str().ok_or(INVALID)?;
    if op != "load" {
        write(cmd, op, &mut net)?
    }
    let lists: Vec<_> = pages("/users/@me/lists?maxResults=100", &mut net)?
        .iter()
        .filter_map(|l| Some(json!({"id":id(&l["id"]).ok()?,"title":l["title"]})))
        .collect();
    let current = lists
        .iter()
        .find(|l| l["id"] == cmd["list"])
        .or_else(|| lists.first())
        .ok_or("Создайте первый список в Google Tasks.")?;
    let selected = id(&current["id"])?;
    let data=pages(&format!("/lists/{selected}/tasks?maxResults=100&showCompleted=true&showHidden=true&showDeleted=false"),&mut net)?;
    let items:Vec<_>=data.iter().filter(|t|t["deleted"]!=true).filter_map(|t|{
 let date=t["due"].as_str().and_then(|s|s.get(..10)).unwrap_or("");
 Some(json!({"id":id(&t["id"]).ok()?,"title":t["title"],"due":date,"done":t["status"]=="completed"}))
 }).collect();
    Ok(json!({"list":selected,"lists":lists,"items":items}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn google_callback_checks_state_and_decodes_once() {
        assert!(callback("GET /?code=bad&state=y HTTP/1.1", "x").is_err());
        assert!(callback("GET /?code=bad&state=x&state=y HTTP/1.1", "x").is_err());
        assert_eq!(
            callback("GET /?code=4%2FABC%2B9&state=x HTTP/1.1", "x").unwrap(),
            "4/ABC+9"
        );
    }
    #[test]
    fn tasks_on_selected_list_and_paging() {
        let mut n = 0;
        let m=run(&json!({"op":"load","list":"b"}),|verb,path,_|{n+=1;assert_eq!(verb,"GET");Ok(match n{
 1=>json!({"items":[{"id":"a","title":"A"}],"nextPageToken":"a+b="}),
 2=>{assert!(path.contains("pageToken=a%2Bb%3D"));json!({"items":[{"id":"b","title":"B"}]})},
 3=>{assert!(path.contains("/lists/b/tasks?")&&path.contains("showHidden=true"));json!({"items":[{"deleted":true,"id":"t"}],"nextPageToken":"next"})},
 4=>json!({"items":[{"id":"e","title":"Чай","due":"2028-02-29T00:00:00.000Z","status":"completed"}]}),_=>panic!()})}).unwrap();
        assert_eq!(m["list"], "b");
        assert_eq!(m["items"][0]["due"], "2028-02-29");
        assert_eq!(m["items"][0]["done"], true);
    }
    #[test]
    fn tasks_once_and_only_with_valid_input() {
        for cmd in [
            json!({"op":"add","list":"a","title":" "}),
            json!({"op":"add","list":"a","title":"x","due":"2026-02-29"}),
            json!({"op":"complete","list":"a","id":"..","done":true}),
        ] {
            assert!(run(&cmd, |_, _, _| panic!()).is_err())
        }
        for (cmd, verb, path, expected) in [
            (
                json!({"op":"add","list":"a","title":" Тест ","due":"2028-02-29"}),
                "POST",
                "/lists/a/tasks",
                json!({"title":"Тест","due":"2028-02-29T00:00:00Z"}),
            ),
            (
                json!({"op":"complete","id":"t","list":"a","done":false}),
                "PATCH",
                "/lists/a/tasks/t",
                json!({"status":"needsAction","completed":null}),
            ),
            (
                json!({"op":"edit","id":"t","list":"a","title":"Новое","due":""}),
                "PATCH",
                "/lists/a/tasks/t",
                json!({"title":"Новое","due":null}),
            ),
            (
                json!({"op":"delete","id":"t","list":"a"}),
                "DELETE",
                "/lists/a/tasks/t",
                Value::Null,
            ),
        ] {
            let mut writes = 0;
            run(&cmd, |method, url, body| {
                if method == "GET" {
                    return Ok(json!({"items":[{"id":"a","title":"A"}]}));
                }
                writes += 1;
                assert_eq!(method, verb);
                assert_eq!(url, path);
                assert_eq!(body.unwrap_or(Value::Null), expected);
                Ok(json!({}))
            })
            .unwrap();
            assert_eq!(writes, 1)
        }
    }
}
