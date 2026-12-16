use super::*;
const SPACE: &str = "ac7abb59-b1fd-4102-b549-78e5443610ac";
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
        assert_eq!(output[index], json!({"spaceId":SPACE,"status":"accepted"}));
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
        assert_eq!(result, vec![json!({"spaceId":SPACE,"id":Uuid::nil()})]);
    }
}
#[test]
fn limits_and_invalid_input() {
    for (n, key, ok) in [(100000, 255, true), (100001, 255, false), (1, 256, false)] {
        assert_eq!(
            prepare(
                &json!({"markdown":"é".repeat(n),"retryKey":"a".repeat(key)}),
                &json!({}),
                "appendDailyNote"
            )
            .is_ok(),
            ok
        );
    }
    for url in ["file:///etc", "https://u:p@example.org", "bad"] {
        assert!(prepare(&json!({"url":url}), &json!({}), "saveWebLink").is_err());
    }
    for items in [
        vec![json!({"markdown":"hi"}); 16],
        vec![json!({"markdown":"hi"}), json!({})],
    ] {
        assert!(
            run(&json!({"spaceId":SPACE}), &items, |_| panic!(
                "unexpected HTTP"
            ))
            .is_err()
        );
    }
}
#[test]
fn wrong_space_and_timeout_do_not_repeat() {
    for correct in [false, true] {
        let mut posts = 0;
        let result = run(
            &json!({"spaceId":SPACE}),
            &[json!({"markdown":"one"}), json!({"markdown":"two"})],
            |req| {
                if req.method == "GET" {
                    return Ok(reply(json!({"id":if correct{SPACE}else{"invalid"}})));
                }
                posts += 1;
                Err("timeout".into())
            },
        );
        assert!(result.is_err());
        assert_eq!(posts, usize::from(correct));
    }
}
