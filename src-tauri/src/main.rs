#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // SAFETY: no other thread exists yet.
    #[cfg(target_os = "linux")]
    unsafe {
        nuzky_app::system_libva::prefer()
    };
    // SAFETY: no other thread exists yet.
    unsafe { nuzky_analysis::keep_vulkan_fp32() };
    #[cfg(all(target_os = "macos", debug_assertions))]
    nuzky_app::test_bridge::take_token();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("plugin-sandbox") => nuzky_mcp::plugins::sandbox_main(),
        Some("mcp") => {
            let cache = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("nuzky");
            nuzky_mcp::bridge::run_args(&args[1..], cache)
        }
        // What the `nuzky` command starts (crates/cli/src/command.rs).
        Some("cli") => {
            nuzky_app::terminal::enter();
            if let Err(error) = nuzky_cli::run(args[1..].to_vec()) {
                eprintln!("Error: {error:?}");
                std::process::exit(1);
            }
            return;
        }
        // Windows' installer and uninstaller run these (src-tauri/windows-installer.nsh).
        #[cfg(windows)]
        Some("installed") => nuzky_cli::command::installed(),
        #[cfg(windows)]
        Some("uninstalling") => nuzky_cli::command::uninstalling(),
        _ => return nuzky_app::run(),
    };
    if let Err(error) = done {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}
