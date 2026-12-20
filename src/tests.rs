use super::*;
const SPACE: &str = "ac7abb59-b1fd-4102-b549-78e5443610ac";
fn success(row: &Outcome, index: u32) -> Value {
    let Outcome::Item(item) = row else {
        panic!("expected a successful write")
    };
    assert_eq!(item.port, "main");
    let origin = item.origin.as_ref().unwrap();
    assert_eq!((origin.port.as_str(), origin.index), ("main", index));
    serde_json::from_str(&item.item).unwrap()
}
fn failure(row: &Outcome, index: u32) -> &str {
    let Outcome::Failure(error) = row else {
        panic!("expected an item error")
    };
    assert_eq!(
        (error.origin.port.as_str(), error.origin.index),
        ("main", index)
    );
    &error.message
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
    assert_eq!(output.len(), 2);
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
            success(&output[index], index as u32),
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
        let mut methods = vec![];
        let result = run(
            &json!({"spaceId":SPACE,"operation":op,"structureId":"RootPage"}),
            &[json!({"markdown":"hi","url":"https://example.org"})],
            0,
            false,
            |_, _| panic!("default"),
            |req| {
                methods.push(req.method.clone());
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
                Ok(HttpResponse {
                    status: 201,
                    headers: vec![("X-Request-Id".into(), "private".into())],
                    ..reply(json!({"id":Uuid::nil(), "status":"created", "body":"private"}))
                })
            },
        )
        .unwrap();
        assert_eq!(methods, ["GET", "POST"]);
        assert_eq!(result.len(), 1);
        assert_eq!(
            success(&result[0], 0),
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
fn one_lookup_and_distinct_keys_and_origins_across_windows() {
    for n in [0, 1, 15, 16, 31, 1024] {
        let mut calls = (0, 0);
        for offset in (0..n.max(1)).step_by(15) {
            let items = vec![json!({"markdown":"hi"}); (n - offset).min(15)];
            let rows = run(
                &json!({"spaceId":SPACE,"retryKey":"{{ $json.key }}"}),
                &items,
                offset as u32,
                true,
                |name, origin| {
                    assert_eq!((name, origin.port.as_str()), ("retryKey", "main"));
                    Ok(json!(format!("key-{}", origin.index)))
                },
                |req| {
                    if req.method == "GET" {
                        assert_eq!(calls, (0, 0));
                        assert_eq!(req.url, format!("{BASE}/space"));
                        assert!(
                            !req.headers
                                .iter()
                                .any(|(name, _)| name == "Idempotency-Key")
                        );
                        calls.0 += 1
                    } else {
                        assert_eq!(req.method, "POST");
                        assert!(
                            req.headers
                                .contains(&("Idempotency-Key".into(), format!("key-{}", calls.1)))
                        );
                        calls.1 += 1
                    }
                    Ok(reply(json!({"id":SPACE})))
                },
            )
            .unwrap();
            assert_eq!(rows.len(), items.len());
            for (index, row) in rows.iter().enumerate() {
                assert_eq!(
                    success(row, (offset + index) as u32),
                    json!({"spaceId":SPACE,"status":"accepted"})
                );
            }
        }
        assert_eq!(calls, (1, n));
    }
}
#[test]
fn validation_failure_stops_or_collects_with_global_origins() {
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
        assert_eq!(rows.len(), writes + 1);
        let receipt = json!({"spaceId":SPACE,"status":"accepted"});
        assert_eq!(success(&rows[0], 15), receipt);
        assert!(failure(&rows[1], 16).contains("Markdown"));
        if collect {
            assert_eq!(success(&rows[2], 17), receipt);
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
        let mut methods = vec![];
        let rows = run(
            &json!({"spaceId":SPACE,"operation":"createObject","structureId":"RootPage"}),
            &[json!({"markdown":"one"})],
            0,
            false,
            |_, _| panic!(),
            |req| {
                methods.push(req.method.clone());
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
        assert_eq!(methods, ["GET", "POST"]);
        assert_eq!(rows.len(), 1);
        let message = failure(&rows[0], 0);
        assert!(message.contains(hint) && message.contains(&status.to_string()));
        assert!(!message.contains("sentinel"));
    }
}

#[test]
fn failed_lookup_never_writes_even_when_collecting() {
    for lookup in [
        Err("transport sentinel".into()),
        Ok(HttpResponse {
            status: 403,
            ..reply(json!({"id":SPACE}))
        }),
        Ok(reply(json!({"id":Uuid::nil()}))),
    ] {
        let mut lookup = Some(lookup);
        let result = run(
            &json!({"spaceId":SPACE}),
            &[json!({"markdown":"one"}), json!({"markdown":"two"})],
            0,
            true,
            |_, _| panic!(),
            |req| {
                assert_eq!(req.method, "GET");
                lookup.take().expect("only one lookup")
            },
        );
        assert!(
            matches!(result, Err(NodeError::Execution(message)) if !message.contains("sentinel"))
        );
        assert!(lookup.is_none());
    }
}

#[test]
fn lost_acknowledgement_or_missing_id_never_replays_a_write() {
    use guest::exports::wormation::node::node::Guest;
    assert!(!Capacities::descriptors()[0].automatic_retry);
    let items = [
        json!({"markdown":"one","url":"https://example.org/a"}),
        json!({"markdown":"two","url":"https://example.org/b"}),
    ];
    for op in ["appendDailyNote", "createObject", "saveWebLink"] {
        let config = json!({
            "operation": op, "structureId": "RootPage",
            "spaceId": SPACE, "retryKey": "{{ $json.key }}"
        });
        for collect in [false, true] {
            let mut keys = vec![];
            let rows = run(
                &config,
                &items,
                15,
                collect,
                |_, origin| Ok(json!(format!("key-{}", origin.index))),
                |req| {
                    assert_eq!(req.method, "POST");
                    let (_, key) = req
                        .headers
                        .into_iter()
                        .find(|(k, _)| k == "Idempotency-Key")
                        .expect("key on every write");
                    keys.push(key);
                    if keys.len() == 1 {
                        if op == "appendDailyNote" {
                            return Err("timeout sentinel".into());
                        }
                        return Ok(reply(json!({"detail":"sentinel"})));
                    }
                    Ok(reply(json!({"id":Uuid::nil()})))
                },
            )
            .unwrap();
            assert_eq!(keys, &["key-15", "key-16"][..1 + usize::from(collect)]);
            assert_eq!(rows.len(), keys.len());
            assert_eq!(
                failure(&rows[0], 15),
                "Check the space before repeating the write"
            );
            if collect {
                let expected = if op == "appendDailyNote" {
                    json!({"spaceId":SPACE,"status":"accepted"})
                } else {
                    json!({"spaceId":SPACE,"id":Uuid::nil()})
                };
                assert_eq!(success(&rows[1], 16), expected);
            }
        }
    }
}
