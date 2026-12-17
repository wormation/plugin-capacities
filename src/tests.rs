use super::*;
const SPACE: &str = "ac7abb59-b1fd-4102-b549-78e5443610ac";
fn success(row: &Outcome) -> Value {
    let Outcome::Item(item) = row else {
        panic!("expected a successful write")
    };
    serde_json::from_str(&item.item).unwrap()
}
fn reply(body: Value) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: vec![],
        body: body.to_string().into_bytes(),
    }
}
#[test]
fn append_preflights_once_and_accepts_empty_replies() {
    let mut calls = vec![];
    let output = run(
        &json!({"spaceId":SPACE,"date":"2024-02-29","retryKey":"{{ $json.key }}"}),
        &[
            json!({"markdown":"first","key":"a"}),
            json!({"markdown":"second","key":"b"}),
        ],
        0,
        false,
        |name, origin| {
            Ok(match name {
                "date" => json!("2024-02-29"),
                "retryKey" => json!(if origin.index == 0 { "a" } else { "b" }),
                _ => panic!("unexpected render"),
            })
        },
        |req| {
            calls.push(req);
            if calls.len() == 1 {
                Ok(reply(json!({"id":SPACE})))
            } else {
                Ok(HttpResponse {
                    status: 204,
                    headers: vec![],
                    body: vec![],
                })
            }
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, format!("{BASE}/space"));
    for (index, (md, key)) in [("first", "a"), ("second", "b")].into_iter().enumerate() {
        let r = &calls[index + 1];
        assert_eq!(r.method, "POST");
        assert_eq!(r.url, format!("{BASE}/blocks/daily-note/append"));
        assert!(r.headers.contains(&("Idempotency-Key".into(), key.into())));
        assert_eq!(
            serde_json::from_slice::<Value>(r.body.as_ref().unwrap()).unwrap(),
            json!({"markdown":md,"date":"2024-02-29T00:00:00.000Z"})
        );
        assert_eq!(r.max_response_bytes, 0);
        assert_eq!(
            success(&output[index]),
            json!({"spaceId":SPACE,"status":"accepted"})
        );
    }
}
#[test]
fn object_and_link() {
    for (op, path, body) in [
        (
            "createObject",
            "markdown",
            json!({"structureId":"RootPage","markdown":"hi"}),
        ),
        ("saveWebLink", "url", json!({"url":"https://example.org/"})),
    ] {
        let result = run(
            &json!({"spaceId":SPACE,"operation":op,"structureId":"RootPage"}),
            &[json!({"markdown":"hi","url":"https://example.org"})],
            0,
            false,
            |_, _| panic!("default"),
            |req| {
                assert!(
                    req.headers
                        .contains(&("X-Capacities-Api-Version".into(), "1.0.0".into()))
                );
                if req.method == "GET" {
                    return Ok(reply(json!({"id":SPACE})));
                }
                assert_eq!(req.url, format!("{BASE}/object/{path}"));
                assert_eq!(
                    serde_json::from_slice::<Value>(&req.body.unwrap()).unwrap(),
                    body
                );
                Ok(reply(json!({"id":Uuid::nil()})))
            },
        )
        .unwrap();
        assert_eq!(
            success(&result[0]),
            json!({"spaceId":SPACE,"id":Uuid::nil()})
        );
    }
}
#[test]
fn limits_and_invalid_input() {
    for (n, key, ok) in [(100000, 255, true), (100001, 255, false), (1, 256, false)] {
        assert_eq!(
            prepare(
                &json!({"markdown":"é".repeat(n),"retryKey":"a".repeat(key)}),
                &json!({}),
                "appendDailyNote",
                |name| Ok(if name == "markdown" {
                    json!("é".repeat(n))
                } else {
                    json!("a".repeat(key))
                })
            )
            .is_ok(),
            ok
        );
    }
    for url in ["file:///etc", "https://u:p@example.org", "bad"] {
        assert!(
            prepare(&json!({"url":url}), &json!({}), "saveWebLink", |_| Ok(
                json!(url)
            ))
            .is_err()
        );
    }
}
#[test]
fn window_counts_and_global_failures() {
    for n in [0, 1, 15, 16, 31, 1024] {
        let mut calls = (0, 0);
        for offset in (0..n.max(1)).step_by(15) {
            let items = vec![json!({"markdown":"hi"}); (n - offset).min(15)];
            let rows = run(
                &json!({"spaceId":SPACE}),
                &items,
                offset as u32,
                true,
                |_, _| panic!(),
                |req| {
                    if req.method == "GET" {
                        calls.0 += 1
                    } else {
                        calls.1 += 1
                    }
                    Ok(reply(json!({"id":SPACE})))
                },
            )
            .unwrap();
            assert_eq!(rows.len(), items.len());
        }
        assert_eq!(calls, (1, n));
    }
    for collect in [false, true] {
        let mut writes = 0;
        let rows = run(
            &json!({"spaceId":SPACE}),
            &[
                json!({"markdown":"first"}),
                json!({}),
                json!({"markdown":"last"}),
            ],
            15,
            collect,
            |_, _| panic!(),
            |req| {
                assert_eq!(req.method, "POST");
                writes += 1;
                Ok(reply(Value::Null))
            },
        )
        .unwrap();
        assert_eq!(writes, 1 + usize::from(collect));
        assert!(matches!(&rows[1],Outcome::Failure(err) if err.origin.index==16));
        if collect {
            assert!(
                matches!(&rows[2],Outcome::Item(item) if item.origin.as_ref().unwrap().index==17)
            )
        }
    }
}
#[test]
fn rejected_writes_explain_the_remedy_without_echoing_provider_data() {
    for (status, hint) in [
        (403, "read/write scopes"),
        (422, "supports Markdown"),
        (429, "rate limit"),
    ] {
        let rows = run(
            &json!({"spaceId":SPACE,"operation":"createObject","structureId":"RootPage"}),
            &[json!({"markdown":"one"})],
            0,
            false,
            |_, _| panic!(),
            |req| {
                Ok(if req.method == "GET" {
                    reply(json!({"id":SPACE}))
                } else {
                    HttpResponse {
                        status,
                        ..reply(json!({"detail":"sentinel"}))
                    }
                })
            },
        )
        .unwrap();
        let [Outcome::Failure(err)] = &rows[..] else {
            panic!()
        };
        assert!(err.message.contains(hint) && err.message.contains(&status.to_string()));
        assert!(!err.message.contains("sentinel"));
    }
}

#[test]
fn wrong_space_and_timeout_do_not_repeat() {
    for correct in [false, true] {
        let mut posts = 0;
        let result = run(
            &json!({"spaceId":SPACE}),
            &[json!({"markdown":"one"}), json!({"markdown":"two"})],
            0,
            false,
            |_, _| panic!(),
            |req| {
                if req.method == "GET" {
                    return Ok(reply(json!({"id":if correct{SPACE}else{"invalid"}})));
                }
                posts += 1;
                Err("timeout".into())
            },
        );
        if correct {
            assert!(matches!(&result.unwrap()[..],[Outcome::Failure(err)] if err.origin.index==0));
        } else {
            assert!(result.is_err())
        }
        assert_eq!(posts, usize::from(correct));
    }
}
