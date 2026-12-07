// No console window, also in dev builds (mmk.log has what it would show).
#![windows_subsystem = "windows"]

fn main() {
    mmk_lib::run()
}
