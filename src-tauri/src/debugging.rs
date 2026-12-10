//! WebView2 remote debugging (DevTools over a port) comes from `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, which WebView2
//! reads from the process's environment. Whoever started MMK may have set it. A build made for release (without the
//! `dev` feature) takes those switches out before any WebView starts: anything on this PC (a web page, too, with
//! `--remote-allow-origins=*`) could otherwise drive the app's pages. Dev builds keep them and say so in the log.

/// The variable WebView2 reads its extra switches from.
pub const VAR: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";

/// The switches that open the WebView to another program.
const SWITCHES: [&str; 3] = [
    "--remote-debugging-port",
    "--remote-debugging-pipe",
    "--remote-allow-origins",
];

fn opens(arg: &str) -> bool {
    SWITCHES
        .iter()
        .any(|s| arg == *s || arg.strip_prefix(s).is_some_and(|r| r.starts_with('=')))
}

/// The switches split into those kept and those that open the WebView. Switches are separated by spaces (as WebView2
/// reads the variable).
pub fn split(args: &str) -> (Vec<&str>, Vec<&str>) {
    args.split_whitespace().partition(|a| !opens(a))
}

/// What became of remote debugging at start, for the log once it is open.
#[derive(Debug, PartialEq, Eq)]
pub enum Debugging {
    /// Not asked for.
    Off,
    /// Asked for and taken out (a build made for release).
    Removed(String),
    /// Asked for and left on (a dev build).
    On(String),
}

/// First thing at start, before any thread or WebView: in a build without `dev`, take the switches out of [`VAR`].
pub fn guard() -> Debugging {
    let Some(value) = std::env::var_os(VAR) else {
        return Debugging::Off;
    };
    let value = value.to_string_lossy().into_owned();
    let (kept, open) = split(&value);
    if open.is_empty() {
        return Debugging::Off;
    }
    let open = open.join(" ");
    if cfg!(feature = "dev") {
        return Debugging::On(open);
    }
    let kept = kept.join(" ");
    // SAFETY: called at the start of `run`, before the app starts any thread (std::env::set_var's condition).
    unsafe {
        if kept.is_empty() {
            std::env::remove_var(VAR);
        } else {
            std::env::set_var(VAR, kept);
        }
    }
    Debugging::Removed(open)
}

/// The log line for it, if any.
pub fn told(d: &Debugging) -> Option<String> {
    match d {
        Debugging::Off => None,
        Debugging::Removed(s) => Some(format!(
            "webview: remote debugging switches taken out ({s})"
        )),
        Debugging::On(s) => Some(format!("webview: remote debugging on, dev build ({s})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_debugging_switches_are_taken_out_and_the_rest_kept() {
        let (kept, open) = split(
            "--disable-gpu --remote-debugging-port=9333 --remote-allow-origins=* --lang=zh-TW",
        );
        assert_eq!(kept, ["--disable-gpu", "--lang=zh-TW"]);
        assert_eq!(
            open,
            ["--remote-debugging-port=9333", "--remote-allow-origins=*"]
        );
        assert_eq!(
            split("--remote-debugging-pipe").1,
            ["--remote-debugging-pipe"]
        );
    }

    #[test]
    fn a_switch_that_only_starts_alike_is_kept() {
        let (kept, open) = split("--remote-debugging-portx=1 --remote-allow-originsfoo");
        assert_eq!(kept.len(), 2);
        assert!(open.is_empty());
    }

    #[test]
    fn a_build_for_release_takes_the_switches_out_of_the_variable() {
        // The only test that touches the variable.
        // SAFETY: no other test reads or writes VAR.
        unsafe { std::env::set_var(VAR, "--disable-gpu --remote-debugging-port=9333") };
        let d = guard();
        let now = std::env::var(VAR).unwrap();
        if cfg!(feature = "dev") {
            assert_eq!(d, Debugging::On("--remote-debugging-port=9333".into()));
            assert_eq!(now, "--disable-gpu --remote-debugging-port=9333");
        } else {
            assert_eq!(d, Debugging::Removed("--remote-debugging-port=9333".into()));
            assert_eq!(now, "--disable-gpu");
        }
        unsafe { std::env::set_var(VAR, "--remote-debugging-port=9333") };
        guard();
        assert_eq!(std::env::var_os(VAR).is_none(), !cfg!(feature = "dev"));
        unsafe { std::env::remove_var(VAR) };
        assert_eq!(guard(), Debugging::Off);
    }

    #[test]
    fn the_log_says_which_way_it_went() {
        assert_eq!(told(&Debugging::Off), None);
        assert!(
            told(&Debugging::Removed("--remote-debugging-port=9333".into()))
                .unwrap()
                .contains("taken out")
        );
        assert!(
            told(&Debugging::On("--remote-debugging-port=9333".into()))
                .unwrap()
                .contains("dev build")
        );
    }
}
