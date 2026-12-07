//! The one-shot mode of `valhalla_service config.json <action> '<json or file>'`.

use errors::ValhallaError;
use proto::Api;
use proto::options::Action;
use valhalla::Actor;
use worker::conversions::options_action_enum_parse;

/// What the one-shot mode prints and returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneShot {
    /// Written to stdout, followed by a newline.
    pub stdout: Vec<u8>,
    /// Written to stderr, followed by a newline.
    pub stderr: String,
    pub exit_code: i32,
}

/// Answers `request_arg` (a file whose content is the request, or the request itself) for
/// `action_arg`. Errors are serialized to stdout with exit code 1; standard exceptions become
/// error 599.
pub fn one_shot(actor: &mut Actor, action_arg: &str, request_arg: &str) -> OneShot {
    let fail = |stderr: &str| OneShot {
        stdout: Vec::new(),
        stderr: stderr.to_string(),
        exit_code: 1,
    };
    let Some(action) = options_action_enum_parse(action_arg) else {
        return fail("Unknown action");
    };
    // the C++ switch has no centroid
    if action == Action::Centroid {
        return fail("Unknown action");
    }

    // a file holds the request, otherwise the argument is the request
    let request = match std::fs::read(request_arg) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => {
                tracing::error!("{e}");
                return fail("");
            }
        },
        Err(_) => request_arg.to_string(),
    };

    let mut api = Api::default();
    match actor.action(action, &request, None, Some(&mut api)) {
        Ok(stdout) => OneShot {
            stdout,
            stderr: String::new(),
            exit_code: 0,
        },
        Err(e) => {
            let e: ValhallaError = e.into_valhalla(599);
            OneShot {
                stdout: actor.backend().serialize_error(&e, &mut api),
                stderr: String::new(),
                exit_code: 1,
            }
        }
    }
}
