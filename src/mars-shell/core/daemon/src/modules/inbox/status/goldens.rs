
use super::*;

const GOLDENS: &str = include_str!("../../../../../goldens/inbox_status.jsonl");
const NOW: i64 = 1_794_729_600;

fn without_tooltips(people: &Value) -> Value {
    let mut people = people.clone();
    for person in people.as_array_mut().unwrap() {
        person.as_object_mut().unwrap().remove("tooltip");
    }
    people
}

#[test]
fn people_against_their_python() {
    let mut n = 0;
    for line in GOLDENS.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let mut book = Book::default();
        for op in c["ops"].as_array().unwrap() {
            let s = op[1].as_str().unwrap();
            match op[0].as_str().unwrap() {
                "got" => book.got(
                    s,
                    op[2]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|m| m.as_object().unwrap().clone())
                        .collect(),
                ),
                "muted" => book.got_muted(
                    s,
                    op[2]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|m| m.as_str().unwrap().to_string())
                        .collect(),
                ),
                "face" => {
                    book.set_face(
                        PosterKey {
                            service: s.into(),
                            sender: op[2].as_str().unwrap().into(),
                        },
                        Face {
                            name: op[3][0].as_str().unwrap().into(),
                            picture: op[3][1].as_str().unwrap().into(),
                        },
                    );
                }
                "message" => book.message(s, op[2].as_object().unwrap().clone()),
                _ => {
                    book.deleted(s, op[2].as_str().unwrap());
                }
            }
        }
        let got: Vec<Value> = book
            .people(NOW)
            .iter()
            .map(|p| {
                let mut r = p.row(NOW);
                let o = r.as_object_mut().unwrap();
                o.remove("id");
                o.remove("tooltip");
                let ids: Vec<Value> = p.posts.iter().map(|m| m["id"].clone()).collect();
                o.insert("posts".into(), ids.into());
                r
            })
            .collect();
        assert_eq!(Value::Array(got), without_tooltips(&c["people"]), "{line}");
        n += 1;
    }
    assert_eq!(n, 28);
}
