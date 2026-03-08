use nox_cli::protocol::{
    validate_envelope, validate_event_stream, CommandEnvelope, CommandSource, NoxEvent,
    ProtocolError,
};

#[test]
fn command_envelope_schema() {
    let env = CommandEnvelope {
        v: "1".to_string(),
        id: "abc".to_string(),
        name: "core.ping".to_string(),
        ts: "2026-02-25T00:00:00Z".to_string(),
        source: CommandSource {
            kind: "cli".to_string(),
            session_id: None,
            user_id: None,
        },
        scope: None,
        mode: None,
        dedupe: None,
        authz: None,
        input: None,
    };

    assert!(validate_envelope(&env).is_ok());
}

#[test]
fn command_envelope_rejects_unknown_version() {
    let env = CommandEnvelope {
        v: "2".to_string(),
        id: "abc".to_string(),
        name: "core.ping".to_string(),
        ts: "2026-02-25T00:00:00Z".to_string(),
        source: CommandSource {
            kind: "cli".to_string(),
            session_id: None,
            user_id: None,
        },
        scope: None,
        mode: None,
        dedupe: None,
        authz: None,
        input: None,
    };

    assert_eq!(
        validate_envelope(&env),
        Err(ProtocolError::UnsupportedVersion("2".to_string()))
    );
}

#[test]
fn event_stream_requires_single_result() {
    let events = vec![
        NoxEvent::Log {
            level: "info".to_string(),
            msg: "hello".to_string(),
            ts: "2026-02-25T00:00:00Z".to_string(),
        },
        NoxEvent::Result {
            ok: true,
            output: None,
            error: None,
            ts: "2026-02-25T00:00:01Z".to_string(),
        },
    ];

    assert!(validate_event_stream(&events).is_ok());
}

#[test]
fn event_stream_rejects_multiple_results() {
    let events = vec![
        NoxEvent::Result {
            ok: true,
            output: None,
            error: None,
            ts: "2026-02-25T00:00:01Z".to_string(),
        },
        NoxEvent::Result {
            ok: true,
            output: None,
            error: None,
            ts: "2026-02-25T00:00:02Z".to_string(),
        },
    ];

    assert_eq!(
        validate_event_stream(&events),
        Err(ProtocolError::MultipleResults)
    );
}

#[test]
fn event_stream_rejects_result_not_last() {
    let events = vec![
        NoxEvent::Result {
            ok: true,
            output: None,
            error: None,
            ts: "2026-02-25T00:00:01Z".to_string(),
        },
        NoxEvent::Log {
            level: "info".to_string(),
            msg: "late".to_string(),
            ts: "2026-02-25T00:00:02Z".to_string(),
        },
    ];

    assert_eq!(
        validate_event_stream(&events),
        Err(ProtocolError::ResultNotTerminal)
    );
}
