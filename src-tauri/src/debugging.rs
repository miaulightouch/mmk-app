//! WebView2 takes extra browser switches from the `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` variable of the process
//! that hosts it, and whoever started MMK may have set it: `--remote-debugging-port` there (with
//! `--remote-allow-origins=*`) lets anything on this PC drive the app's pages over DevTools. A build made for release
//! (a release profile build: no `debug_assertions`) removes the whole variable before any WebView starts: the browser reads switches in more
//! spellings than a filter would know (`-x`, `/x`, any case, quoted), and the app's own switches come from its config,
//! not from there. Debug builds keep it (replays and tests are inspected over DevTools) and say so in the log.
//!
//! Not covered here: WebView2 also reads the same setting from a registry policy
//! (`Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments`, value named after the exe, HKLM then
//! HKCU) when no such variable is set.

/// The variable WebView2 reads its extra switches from.
pub const VAR: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";

/// Whether one switch, as the browser reads it (any of `--`, `-`, `/` in front, any case, maybe quoted), opens the
/// WebView to another program. For the log only: a release build removes every switch.
fn opens(arg: &str) -> bool {
    let a = arg
        .trim_matches(|c| c == '"' || c == '\'')
        .to_ascii_lowercase();
    let name = a.trim_start_matches(['-', '/']);
    let name = name.split('=').next().unwrap_or_default();
    matches!(
        name,
        "remote-debugging-port" | "remote-debugging-pipe" | "remote-allow-origins"
    )
}

/// The switches in the variable that open the WebView (split on spaces), for the log.
pub fn opening(args: &str) -> Vec<&str> {
    args.split_whitespace().filter(|a| opens(a)).collect()
}

/// What became of the variable at start, for the log once it is open.
#[derive(Debug, PartialEq, Eq)]
pub enum Debugging {
    /// Not set, or nothing in it opens the WebView (a debug build).
    Off,
    /// Removed (a build made for release); what it held.
    Removed(String),
    /// Left on (a debug build); the switches that open the WebView.
    On(String),
}

/// First thing at start, before any thread or WebView: in a build made for release, remove [`VAR`].
pub fn guard() -> Debugging {
    let Some(value) = std::env::var_os(VAR) else {
        return Debugging::Off;
    };
    let value = value.to_string_lossy().into_owned();
    if cfg!(debug_assertions) {
        let open = opening(&value);
        return match open.is_empty() {
            true => Debugging::Off,
            false => Debugging::On(open.join(" ")),
        };
    }
    // SAFETY: called at the start of `run`, before the app starts any thread (std::env::remove_var's condition).
    unsafe { std::env::remove_var(VAR) };
    Debugging::Removed(value)
}

/// The log line for it, if any.
pub fn told(d: &Debugging) -> Option<String> {
    match d {
        Debugging::Off => None,
        Debugging::Removed(s) => Some(format!("webview: {VAR} removed ({s})")),
        Debugging::On(s) => Some(format!("webview: remote debugging on, debug build ({s})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_the_browser_reads_is_seen() {
        for s in [
            "--remote-debugging-port=9333",
            "-remote-debugging-port=9333",
            "/remote-debugging-port=9333",
            "--REMOTE-DEBUGGING-PORT=9333",
            "\"--remote-debugging-port=9333\"",
            "--remote-debugging-pipe",
            "--remote-allow-origins=*",
        ] {
            assert!(opens(s), "{s}");
        }
        for s in [
            "--disable-gpu",
            "--remote-debugging-portx=1",
            "--lang=zh-TW",
        ] {
            assert!(!opens(s), "{s}");
        }
        assert_eq!(
            opening("--disable-gpu -Remote-Debugging-Port=1 --lang=zh-TW"),
            ["-Remote-Debugging-Port=1"]
        );
    }

    #[test]
    fn a_build_for_release_removes_the_variable_whatever_it_holds() {
        // The only test that touches the variable.
        // SAFETY: no other test reads or writes VAR.
        unsafe { std::env::set_var(VAR, "--disable-gpu /REMOTE-DEBUGGING-PORT=9333") };
        let d = guard();
        if cfg!(debug_assertions) {
            assert_eq!(d, Debugging::On("/REMOTE-DEBUGGING-PORT=9333".into()));
            assert!(std::env::var_os(VAR).is_some());
        } else {
            assert_eq!(
                d,
                Debugging::Removed("--disable-gpu /REMOTE-DEBUGGING-PORT=9333".into())
            );
            assert!(std::env::var_os(VAR).is_none());
        }
        unsafe { std::env::set_var(VAR, "--disable-gpu") };
        let d = guard();
        assert_eq!(d == Debugging::Off, cfg!(debug_assertions));
        assert_eq!(std::env::var_os(VAR).is_none(), !cfg!(debug_assertions));
        unsafe { std::env::remove_var(VAR) };
        assert_eq!(guard(), Debugging::Off);
    }

    #[test]
    fn the_log_says_which_way_it_went() {
        assert_eq!(told(&Debugging::Off), None);
        assert!(
            told(&Debugging::Removed("x".into()))
                .unwrap()
                .contains("removed")
        );
        assert!(
            told(&Debugging::On("--remote-debugging-port=1".into()))
                .unwrap()
                .contains("debug build")
        );
    }
}
