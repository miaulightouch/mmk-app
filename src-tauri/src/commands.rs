//! The one list of the commands the UI can call.
//!
//! `commands!` (called once, in lib.rs) takes each command's function and, for a command a page opened from
//! another device may call too, how such a call is answered. From that one list come the window's
//! `invoke_handler`, the web view's `/api/<command>` (web.rs looks the command up in `COMMANDS`), and the
//! `Command` type in src/types.ts that the UI's calls and the dev server's stand-in backend are checked
//! against. A command without an answer for viewers is the window's alone.

use crate::msg::Msg;
use std::{future::Future, pin::Pin};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use tauri::AppHandle;

pub struct Command {
    /// As the UI calls it.
    pub name: &'static str,
    /// Answers a viewer's call; `None` for a command of the app's own window only.
    pub web: Option<Web>,
}

pub type Web = fn(AppHandle, Args) -> Pin<Box<dyn Future<Output = Answer> + Send>>;

/// The answer as JSON, or why there is none.
pub type Answer = Result<String, Refused>;

#[derive(Debug, PartialEq)]
pub enum Refused {
    /// The call's arguments are not the command's.
    Args(Msg),
    /// What was asked for is not there.
    NotFound(Msg),
    /// The command is not open to viewers now.
    Forbidden(Msg),
    /// The answer could not be written.
    Failed(Msg),
}

/// A call's arguments by name, as the window's commands take them.
pub struct Args(Map<String, Value>, bool);

impl Args {
    /// From a request's body: a JSON object, or nothing.
    pub fn parse(body: &str) -> Result<Self, Refused> {
        if body.trim().is_empty() {
            return Ok(Self(Map::new(), false));
        }
        serde_json::from_str(body)
            .map(|m| Self(m, false))
            .map_err(|e| Refused::Args(Msg::with("err.web.badArgs", &[("e", &e)])))
    }

    /// The call came with the admin key (set by the server from the request, never from its body).
    pub fn admin(&self) -> bool {
        self.1
    }

    /// The same call, from an admin or not.
    pub fn with_admin(mut self, admin: bool) -> Self {
        self.1 = admin;
        self
    }

    /// The argument `name`, as the type the command takes it as; one left out is `null`.
    pub fn get<T: DeserializeOwned>(&mut self, name: &str) -> Result<T, Refused> {
        serde_json::from_value(self.0.remove(name).unwrap_or(Value::Null)).map_err(|e| {
            Refused::Args(Msg::with(
                "err.web.badArgs",
                &[("e", &format!("{name}: {e}"))],
            ))
        })
    }
}

/// A command's answer.
pub fn ok<T: Serialize>(v: T) -> Answer {
    serde_json::to_string(&v).map_err(|e| Refused::Failed(Msg::text(e)))
}

/// The answer of a command that fails when what it is asked about is not there.
pub fn found<T: Serialize>(r: Result<T, Msg>) -> Answer {
    ok(r.map_err(Refused::NotFound)?)
}

/// Defines `COMMANDS` and `invoke_handler()` where it is called. Each entry is a command's function, after
/// any `#[cfg(...)]`, and for a command viewers get too `=> |app, args| answer`: `app` is the `AppHandle`,
/// `args` the call's `Args`, and the answer an `Answer` (the body may use `?` and `.await`).
macro_rules! commands {
    ($( $(#[cfg($($cfg:tt)*)])* $($path:ident)::+ $(=> |$app:ident, $args:ident| $web:expr)? ),* $(,)?) => {
        pub(crate) static COMMANDS: &[$crate::commands::Command] = &[$(
            $(#[cfg($($cfg)*)])*
            $crate::commands::Command { name: $crate::commands::commands!(@name $($path)::+), web: $crate::commands::commands!(@web $(|$app, $args| $web)?) },
        )*];

        fn invoke_handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$( $(#[cfg($($cfg)*)])* $($path)::+ ),*]
        }
    };
    (@name $name:ident) => { stringify!($name) };
    (@name $module:ident :: $($rest:ident)::+) => { $crate::commands::commands!(@name $($rest)::+) };
    (@web) => { None };
    (@web |$app:ident, $args:ident| $web:expr) => {{
        #[allow(unused_mut, unused_variables)]
        fn web($app: tauri::AppHandle, mut $args: $crate::commands::Args) -> std::pin::Pin<Box<dyn std::future::Future<Output = $crate::commands::Answer> + Send>> {
            Box::pin(async move { $web })
        }
        Some(web as $crate::commands::Web)
    }};
}
pub(crate) use commands;

pub fn find(name: &str) -> Option<&'static Command> {
    crate::COMMANDS.iter().find(|c| c.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_come_by_name_and_one_left_out_is_null() {
        let mut a = Args::parse(r#"{"id":7,"have":[1,2]}"#).unwrap();
        assert_eq!(a.get::<u32>("id"), Ok(7));
        assert_eq!(a.get::<Option<Vec<u64>>>("have"), Ok(Some(vec![1, 2])));
        assert_eq!(a.get::<Option<u32>>("from"), Ok(None));
        assert!(matches!(a.get::<f64>("at"), Err(Refused::Args(_))));
    }

    #[test]
    fn no_body_is_no_arguments() {
        assert_eq!(Args::parse("").unwrap().get::<Option<u32>>("id"), Ok(None));
        assert!(matches!(Args::parse("[1]"), Err(Refused::Args(_))));
    }

    #[test]
    fn names_are_without_the_module_and_only_once() {
        let names: Vec<&str> = crate::COMMANDS.iter().map(|c| c.name).collect();
        assert!(names.contains(&"extensions") && names.contains(&"status"));
        let mut once = names.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), names.len());
    }

    #[test]
    fn viewers_get_nothing_that_changes_anything() {
        for name in [
            "set_prefs",
            "delete_fights",
            "export_fight",
            "ext_call",
            "install_update",
            "web_access",
            "open_records_dir",
            "ext_open_dir",
        ] {
            assert!(find(name).is_some_and(|c| c.web.is_none()), "{name}");
        }
        // These two only with the admin key (`Args::admin`).
        assert!(
            find("set_config").is_some_and(|c| c.web.is_some())
                && find("start_live").is_some_and(|c| c.web.is_some())
        );
        assert!(find("status").is_some_and(|c| c.web.is_some()));
        assert!(find("no_such_command").is_none());
    }
}
