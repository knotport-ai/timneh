use super::*;

#[test]
fn builds_one_fixed_request_per_selected_object() {
    let credential = json!({"token": "fixture", "user_access_token": "fixture"});
    for (kind, id, url, auth) in [
        (
            "github-issue",
            "example/project/12",
            "https://api.github.com/repos/example/project/issues/12",
            "Bearer fixture",
        ),
        (
            "github-pull-request",
            "example/project/12",
            "https://api.github.com/repos/example/project/pulls/12",
            "Bearer fixture",
        ),
        (
            "notion-page",
            "00000000-0000-0000-0000-000000000001",
            "https://api.notion.com/v1/pages/00000000-0000-0000-0000-000000000001/markdown",
            "Bearer fixture",
        ),
        (
            "discord-message",
            "123/789",
            "https://discord.com/api/v10/channels/123/messages/789",
            "Bot fixture",
        ),
        (
            "figma-node",
            "Example/9-2",
            "https://api.figma.com/v1/files/Example/nodes",
            "",
        ),
        (
            "linear-issue",
            "TEAM-10",
            "https://api.linear.app/graphql",
            "fixture",
        ),
        (
            "facebook-page-post",
            "123_789",
            "https://graph.facebook.com/v24.0/123_789",
            "Bearer fixture",
        ),
        (
            "granola-note",
            "not_example",
            "https://public-api.granola.ai/v1/notes/not_example",
            "Bearer fixture",
        ),
        (
            "lark-mail",
            "feishu/user+fixture@example.test/msg=",
            "https://open.feishu.cn/open-apis/mail/v1/user_mailboxes/user%2Bfixture%40example.test/messages/msg%3D",
            "Bearer fixture",
        ),
    ] {
        let request = Request::for_resource(kind, id, &credential).unwrap();
        assert_eq!(request.url, url);
        if auth.is_empty() {
            assert_eq!(request.headers(), [("X-Figma-Token", "fixture")]);
            assert!(request.query().contains(&("ids", "9:2")));
        } else {
            assert!(request.headers().contains(&("Authorization", auth)));
        }
        if kind == "linear-issue" {
            let body = request.body.unwrap();
            assert_eq!(body["variables"]["id"], "TEAM-10");
            assert!(body["query"].as_str().unwrap().starts_with("query "));
            assert!(!body["query"].as_str().unwrap().contains("TEAM-10"));
        } else {
            assert!(request.body.is_none());
        }
    }
}

#[test]
fn rejects_input_that_can_change_the_request_boundary() {
    for (kind, id) in [
        ("github-issue", "example/../12"),
        ("github-pull-request", "example/proj%2Fother/12"),
        ("notion-page", "arbitrary"),
        ("discord-message", "123/456?foo=1"),
        ("figma-node", "Example/1:2,1:3"),
        ("linear-issue", "x\"} { viewer { email }"),
        ("facebook-page-post", "me_feed"),
        ("granola-note", "not_../abcd"),
        ("lark-mail", "other/user@example.test/msg"),
        ("lark-mail", "lark/user@example.test/msg#fragment"),
    ] {
        let credential = json!({"token": "fixture", "user_access_token": "fixture"});
        assert!(Request::for_resource(kind, id, &credential).is_err());
    }
}

#[test]
fn combines_only_the_selected_issue_and_pr_fields() {
    let sample = json!({
        "id": 1234,
        "number": 12,
        "title": "Fixture title",
        "body": "Fixture description",
        "state": "open",
        "created_at": "2026-11-12T10:00:00Z",
        "updated_at": "2026-11-12T11:00:00Z",
        "html_url": "https://example.test/private",
    });
    let issue = parse("github-issue", "example/project/12", &sample).unwrap();
    assert_eq!(issue.text, "Fixture title\n\nFixture description");
    assert_eq!(issue.account.as_deref(), Some("1234"));
    assert_eq!(issue.data.unwrap(), json!({"state": "open"}));
    assert_eq!(
        issue.occurred_at.as_deref(),
        Some("2026-11-12T10:00:00.000Z")
    );

    let mut mixed = sample;
    mixed["pull_request"] = json!({});
    assert!(parse("github-issue", "example/project/12", &mixed).is_err());
    let pull = parse("github-pull-request", "example/project/12", &mixed).unwrap();
    assert_eq!(pull.text, "Fixture title\n\nFixture description");
}

#[test]
fn preserves_notion_markdown_with_provider_truncation_and_without_signed_asset_urls() {
    let page = "00000000-0000-0000-0000-000000000001";
    let snapshot = parse("notion-page", page, &json!({
        "id": page,
        "object": "page_markdown",
        "markdown": "# Fixture\nSee [example](https://example.test/read) and ![asset](https://secure.notion-static.com/fixture?X-Amz-Signature=fixture).",
        "truncated": true,
    })).unwrap();
    assert!(snapshot.text.contains("https://example.test/read"));
    assert!(!snapshot.text.contains("X-Amz-Signature"));
    assert_eq!(snapshot.data.unwrap(), json!({"provider_truncated": true}));
}

#[test]
fn discord_requires_matching_ids_and_readable_message_text() {
    let mut message = json!({"id": "654", "channel_id": "321", "content": "Fixture message", "timestamp": "2026-11-12T10:00:00Z"});
    let snapshot = parse("discord-message", "321/654", &message).unwrap();
    assert_eq!(snapshot.text, "Fixture message");
    assert!(parse("discord-message", "123/654", &message).is_err());
    message["content"] = json!("");
    assert!(parse("discord-message", "321/654", &message).is_err());
}

#[test]
fn reads_only_selected_figma_node_text_and_type() {
    let snapshot = parse("figma-node", "Example/23-7", &json!({
        "thumbnailUrl": "https://example.test/signed",
        "nodes": {"23:7": {"document": {"id": "23:7", "name": "Header", "type": "TEXT", "characters": "Fixture design"}}},
    })).unwrap();
    assert_eq!(snapshot.text, "Header\n\nFixture design");
    assert_eq!(snapshot.data.unwrap(), json!({"node_type": "TEXT"}));
    assert!(
        parse(
            "figma-node",
            "Example/1-2",
            &json!({"nodes": {"1:2": null}})
        )
        .is_err()
    );
}

#[test]
fn linear_rejects_partial_graphql_errors() {
    let mut response = json!({"data": {"issue": {
        "id": "6c08a089-7bed-43a8-908b-94e854354f86",
        "identifier": "TEAM-10",
        "title": "Fixture issue",
        "description": "Fixture description",
        "state": {"name": "In progress"},
    }}});
    let snapshot = parse("linear-issue", "TEAM-10", &response).unwrap();
    assert_eq!(snapshot.text, "Fixture issue\n\nFixture description");
    assert_eq!(snapshot.data.unwrap(), json!({"state": "In progress"}));
    response["errors"] = json!([{"message": "fixture"}]);
    assert!(parse("linear-issue", "TEAM-10", &response).is_err());
}

#[test]
fn extracts_facebook_published_text_with_normalized_offset_timestamp() {
    let mut post = json!({"id": "123_456", "is_published": true, "message": "Fixture post", "created_time": "2026-11-12T10:00:00+0000"});
    let snapshot = parse("facebook-page-post", "123_456", &post).unwrap();
    assert_eq!(snapshot.text, "Fixture post");
    assert_eq!(
        snapshot.occurred_at.as_deref(),
        Some("2026-11-12T10:00:00.000Z")
    );
    post["is_published"] = json!(false);
    assert!(parse("facebook-page-post", "123_456", &post).is_err());
}

#[test]
fn granola_extracts_existing_summary_without_transcript() {
    let note = json!({
        "id": "not_example",
        "title": "Fixture meeting",
        "summary_text": "Fixture summary",
        "transcript": [{"text": "Fixture transcript"}],
        "created_at": "2026-11-12T10:00:00Z"
    });
    let snapshot = parse("granola-note", "not_example", &note).unwrap();
    assert_eq!(snapshot.text, "Fixture meeting\n\nFixture summary");
}

#[test]
fn lark_decodes_plain_text_and_reports_provider_errors() {
    let mut response = json!({"code": 0, "data": {"message": {
        "message_id": "fixture",
        "subject": "Fixture mail",
        "body_plain_text": URL_SAFE_NO_PAD.encode("Fixture content"),
        "body_html": "<p>Fixture HTML</p>",
        "internal_date": "1700000000123"
    }}});
    let selection = "lark/fixture@example.test/fixture";
    let snapshot = parse("lark-mail", selection, &response).unwrap();
    assert_eq!(snapshot.text, "Fixture mail\n\nFixture content");
    assert_eq!(
        snapshot.occurred_at.as_deref(),
        Some("2023-11-14T22:13:20.123Z")
    );
    response["code"] = json!(4);
    assert!(parse("lark-mail", selection, &response).is_err());
}
