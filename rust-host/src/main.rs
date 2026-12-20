#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--self-test"] || args == ["--check-lite"] {
        let result = std::env::current_exe().and_then(|exe| {
            ai_monitor::gui::self_check(exe.parent().unwrap(), args[0] == "--self-test")
        });
        if let Err(err) = result {
            eprintln!("Self-check failed: {err}");
            return std::process::ExitCode::FAILURE;
        }
        println!("AI Monitor {} {} OK", ai_monitor::VERSION, args[0]);
        return std::process::ExitCode::SUCCESS;
    }
    std::process::ExitCode::from(ai_monitor::gui::launch(&args) as u8)
}
