//! Command parsing and execution, shared by both programs.

use crate::cache::Store;
use crate::color::{PRESETS, Rgb};
use crate::error::{Context, Error, Result};
use crate::{batch, folder, guard, menu, picker, update, win};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{IsTerminal as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = r##"Change the color of Windows Explorer folders.

Usage: folder-color <command> [options]

Commands:
  set <path> --color <#RRGGBB> [--portable] [--clean] [--force]
  pick <path> [--portable] [--clean] [--force]
                        choose from the Windows color dialog
  reset <path> [--force]
                        go back to the default icon
  sync <path> [--clean] [--force]
                        recreate portable colors on this computer, for the
                        folder and everything below it
  install-menu [--include-background] [--portable] [--yes]
  uninstall-menu [--purge-cache]
  update [--yes]        look for a new version on GitHub and install it; colored
                        folders keep their color
  list-presets
  list-cache

Options:
  --portable            also save the color in the folder (.folder-color.json),
                        so that 'sync' can recreate it on another computer
  --clean               replace a desktop.ini that came from the internet, which
                        Windows ignores, with a new one; drops its other settings
  --force               allow drive roots and Windows system folders
  --include-background  also show the menu when right-clicking inside a folder
  --yes                 install or update without asking
  --purge-cache         also delete the generated icons; folders that use them
                        lose their color
  -h, --help            show this help
  -V, --version         show the version

In PowerShell, quote the color ("#E53935") or leave out the '#'.
"##;

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Set { path: PathBuf, color: Rgb, options: folder::Options },
    Pick { path: PathBuf, options: folder::Options },
    Reset { path: PathBuf, force: bool },
    Sync { path: PathBuf, options: folder::Options },
    InstallMenu { options: menu::Options, accepted: bool },
    UninstallMenu { purge_cache: bool },
    Update { accepted: bool },
    ListPresets,
    ListCache,
    Help,
    Version,
}

#[derive(Debug, Default)]
struct Report {
    output: String,
    warnings: Vec<String>,
    errors: Vec<String>,
}

/// Entry point of `folder-color.exe`. Exit codes: 0 success, 1 failure, 2 bad
/// usage.
pub fn run_console() -> ExitCode {
    let command = match parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(e) => {
            eprintln!("error: {e}\n\nRun 'folder-color --help' for usage.");
            return ExitCode::from(2);
        }
    };
    match execute(command) {
        Ok(report) => {
            // A closed pipe (for example `| select -First 1`) is not a failure.
            let _ = std::io::stdout().write_all(report.output.as_bytes());
            for warning in report.warnings {
                eprintln!("warning: {warning}");
            }
            for error in &report.errors {
                eprintln!("error: {error}");
            }
            if report.errors.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Entry point of `folder-color-gui.exe`, which has no console: problems are
/// shown in a message box and success is silent. Without arguments, as after a
/// double-click, it offers to install the menu.
pub fn run_gui() -> ExitCode {
    std::panic::set_hook(Box::new(|info| {
        win::show_error(&format!("Unexpected error: {info}"));
    }));
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = if args.is_empty() { gui_install() } else { gui_command(args) };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            win::show_error(&e.to_string());
            ExitCode::FAILURE
        }
    }
}

fn gui_install() -> Result<()> {
    if win::confirm(&install_question(&Store::for_user()?)) {
        let options = menu::Options { include_background: true, portable: false };
        let report = execute(Command::InstallMenu { options, accepted: true })?;
        win::show_notice(&report.output);
    }
    Ok(())
}

fn gui_command(args: Vec<OsString>) -> Result<()> {
    let store = Store::for_user()?;
    let mut command = parse(args)?;
    match &mut command {
        Command::Set { path, options, .. } | Command::Pick { path, options } => {
            let folder = guard::check_target(path, options.force)?;
            if let Some(settings) = folder::downloaded_settings(&folder)
                && !options.clean
            {
                let answer = batch::ask_once(&store, "clean", || {
                    let yes = win::confirm(&clean_question(&folder, &settings));
                    Ok(if yes { "yes" } else { "no" }.into())
                })?;
                if answer != "yes" {
                    return Ok(());
                }
                options.clean = true;
            }
        }
        Command::Reset { .. } => {}
        // The setup programs use these two and report on their own.
        Command::InstallMenu { accepted: true, .. } | Command::UninstallMenu { .. } => {
            return execute(command).map(|_| ());
        }
        Command::Update { accepted: true } => return gui_update(&store, true),
        Command::Update { accepted: false } => {
            // Explorer starts it once per selected folder, like the other entries.
            batch::ask_once(&store, "update", || {
                if let Err(e) = gui_update(&store, false) {
                    win::show_error(&e.to_string());
                }
                Ok(String::new())
            })?;
            return Ok(());
        }
        _ => return Err(Error::new("Run this command with folder-color.exe in a terminal.")),
    }
    for warning in execute(command)?.warnings {
        batch::ask_once(&store, "warning", || {
            win::show_notice(&warning);
            Ok(String::new())
        })?;
    }
    Ok(())
}

/// Like the console command, with a progress window. `--yes` shows only errors.
fn gui_update(store: &Store, accepted: bool) -> Result<()> {
    let notice = |text: &str| {
        if !accepted {
            win::show_notice(text);
        }
    };
    let checking = win::Progress::open("Checking for updates...");
    let found = update::find(store);
    drop(checking);
    let Some(update) = found? else {
        notice(&up_to_date());
        return Ok(());
    };
    if !accepted && !win::ask(&update_question(&update)) {
        return Ok(());
    }
    let progress = win::Progress::open(&format!("Downloading version {}...", update.version));
    let setup = update.download(|done, total| progress.update(done, total));
    drop(progress);
    if let Some(setup) = setup? {
        update.install(&setup)?;
        notice(&updated(&update));
    }
    Ok(())
}

fn up_to_date() -> String {
    format!("Folder Color {} is the latest version.", update::Version::current())
}

fn update_question(update: &update::Update) -> String {
    format!(
        "Folder Color {} is available. You have version {}.\n\n\
         Download it from GitHub and install it now? Colored folders keep their color.",
        update.version,
        update::Version::current()
    )
}

fn updated(update: &update::Update) -> String {
    format!("Folder Color was updated to version {}.", update.version)
}

fn install_question(store: &Store) -> String {
    format!(
        "Folder Color will:\n\n\
         - create its color icons on this computer, in {}\n\
         - add a \"Folder Color\" menu for your user account\n\n\
         No folder is changed until you choose a color for it. Install?",
        store.icons_dir().display()
    )
}

fn clean_question(folder: &Path, settings: &[String]) -> String {
    let dropped = if settings.is_empty() {
        String::new()
    } else {
        format!(" These settings of the old file are removed: {}.", settings.join(", "))
    };
    format!(
        "{}\n\nThis folder has a desktop.ini file from the internet. Windows ignores it, so a \
         color would not show.\n\nReplace it with a new file made on this computer?{dropped}\n\n\
         If you selected several folders, the answer applies to all of them.",
        folder.display()
    )
}

/// Asks in the terminal. Scripts have to pass --yes instead.
fn confirm_in_console(question: &str) -> Result<bool> {
    let stdin = std::io::stdin();
    if !stdin.is_terminal() {
        return Err(Error::new("installing needs your consent; add --yes to give it"));
    }
    eprint!("{question} [y/N] ");
    let mut answer = String::new();
    stdin.read_line(&mut answer).context(|| "cannot read the answer".into())?;
    Ok(matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"))
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command> {
    let mut args = args.into_iter();
    let Some(name) = args.next() else { return Ok(Command::Help) };
    let name = name.to_string_lossy().into_owned();
    let allowed: &[&str] = match name.as_str() {
        "set" => &["--color", "--portable", "--clean", "--force"],
        "pick" => &["--portable", "--clean", "--force"],
        "reset" => &["--force"],
        "sync" => &["--clean", "--force"],
        "install-menu" => &["--include-background", "--portable", "--yes"],
        "uninstall-menu" => &["--purge-cache"],
        "update" => &["--yes"],
        "list-presets" | "list-cache" => &[],
        "-h" | "--help" | "help" => return Ok(Command::Help),
        "-V" | "--version" => return Ok(Command::Version),
        _ => return Err(Error::new(format!("unknown command '{name}'"))),
    };

    let mut path = None;
    let mut color = None;
    let mut flags = Vec::new();
    let mut only_paths = false;
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        if only_paths || !text.starts_with('-') {
            if path.is_some() || !matches!(name.as_str(), "set" | "pick" | "reset" | "sync") {
                return Err(Error::new(format!("unexpected argument '{text}'")));
            }
            path = Some(PathBuf::from(arg));
            continue;
        }
        let (flag, inline) = match text.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_owned())),
            None => (text.as_str(), None),
        };
        match flag {
            "--" if inline.is_none() => only_paths = true,
            "-h" | "--help" => return Ok(Command::Help),
            "--color" if allowed.contains(&flag) => {
                let value = inline
                    .or_else(|| args.next().map(|v| v.to_string_lossy().into_owned()))
                    .ok_or_else(|| {
                        Error::new(
                            "--color needs a value; in PowerShell quote it (\"#E53935\") or leave out the '#'",
                        )
                    })?;
                color = Some(value.parse()?);
            }
            _ if allowed.contains(&flag) && inline.is_none() => flags.push(flag.to_owned()),
            _ => return Err(Error::new(format!("unknown option '{text}' for '{name}'"))),
        }
    }

    let has = |flag: &str| flags.iter().any(|f| f == flag);
    let need_path = || path.ok_or_else(|| Error::new(format!("'{name}' needs a folder path")));
    let options = folder::Options {
        portable: has("--portable"),
        force: has("--force"),
        clean: has("--clean"),
    };
    Ok(match name.as_str() {
        "set" => Command::Set {
            path: need_path()?,
            color: color.ok_or_else(|| Error::new("'set' needs --color <#RRGGBB>"))?,
            options,
        },
        "pick" => Command::Pick { path: need_path()?, options },
        "reset" => Command::Reset { path: need_path()?, force: options.force },
        "sync" => Command::Sync { path: need_path()?, options },
        "install-menu" => Command::InstallMenu {
            options: menu::Options {
                include_background: has("--include-background"),
                portable: options.portable,
            },
            accepted: has("--yes"),
        },
        "uninstall-menu" => Command::UninstallMenu { purge_cache: has("--purge-cache") },
        "update" => Command::Update { accepted: has("--yes") },
        "list-presets" => Command::ListPresets,
        _ => Command::ListCache,
    })
}

fn execute(command: Command) -> Result<Report> {
    let mut report = Report::default();
    let out = &mut report.output;
    match command {
        Command::Help => out.push_str(USAGE),
        Command::Version => line(out, format_args!("folder-color {}", env!("CARGO_PKG_VERSION"))),
        Command::Set { path, color, options } => {
            let done = folder::set_color(&Store::for_user()?, &path, color, options)?;
            line(out, format_args!("{color}  {}", done.folder.display()));
            report.warnings.extend(done.warning);
        }
        Command::Pick { path, options } => {
            // Refuse a bad folder before asking for a color.
            let path = guard::check_target(&path, options.force)?;
            let store = Store::for_user()?;
            match picker::choose(&store, folder::current_color(&path))? {
                Some(color) => {
                    let done = folder::set_color(&store, &path, color, options)?;
                    line(out, format_args!("{color}  {}", done.folder.display()));
                    report.warnings.extend(done.warning);
                }
                None => line(out, format_args!("Cancelled, nothing changed.")),
            }
        }
        Command::Reset { path, force } => {
            let done = folder::reset(&path, force)?;
            line(out, format_args!("default  {}", done.folder.display()));
        }
        Command::Sync { path, options } => {
            let synced = folder::sync(&Store::for_user()?, &path, options)?;
            for (color, folder) in &synced.done {
                line(out, format_args!("{color}  {}", folder.display()));
            }
            line(out, format_args!("{} folders synced", synced.done.len()));
            report.warnings = synced.warnings;
            report.errors = synced.errors;
        }
        Command::InstallMenu { options, accepted } => {
            let store = Store::for_user()?;
            if !accepted && !confirm_in_console(&install_question(&store))? {
                line(out, format_args!("Cancelled, nothing was installed."));
                return Ok(report);
            }
            let exe = std::env::current_exe().context(|| "cannot locate this program".into())?;
            let gui = win::strip_verbatim(&exe.with_file_name("folder-color-gui.exe"));
            menu::Menu::default().install(&store, &gui, options)?;
            line(out, format_args!("Menu installed for the current user: {}", gui.display()));
            line(out, format_args!("On Windows 11 it is under 'Show more options' (Shift+F10)."));
            line(out, format_args!("If you move the program, run install-menu again."));
        }
        Command::UninstallMenu { purge_cache } => {
            let store = Store::for_user()?;
            menu::Menu::default().uninstall()?;
            update::clean_up(&store);
            line(out, format_args!("Menu removed."));
            let icons = store.icons_dir();
            if purge_cache {
                let count = store.purge_icons()?;
                line(out, format_args!("Deleted {count} icons from {}", icons.display()));
                report.warnings.push(
                    "colored folders now show the default icon; \
                     run 'folder-color reset <path>' to clean them up"
                        .into(),
                );
            } else if icons.exists() {
                report.warnings.push(format!(
                    "kept {} because colored folders still use these icons; \
                     add --purge-cache to delete them",
                    icons.display()
                ));
            }
        }
        Command::Update { accepted } => {
            let store = Store::for_user()?;
            let Some(update) = update::find(&store)? else {
                line(out, format_args!("{}", up_to_date()));
                return Ok(report);
            };
            if !accepted && !confirm_in_console(&update_question(&update))? {
                line(out, format_args!("Cancelled, nothing changed."));
                return Ok(report);
            }
            eprintln!("Installing version {}...", update.version);
            if let Some(setup) = update.download(|_, _| true)? {
                update.install(&setup)?;
                line(out, format_args!("{}", updated(&update)));
            }
        }
        Command::ListPresets => {
            for (name, color) in PRESETS {
                line(out, format_args!("{color}  {name}"));
            }
        }
        Command::ListCache => {
            let store = Store::for_user()?;
            let icons = store.list()?;
            for icon in &icons {
                line(
                    out,
                    format_args!("{}  {:>7}  {}", icon.color, icon.bytes, icon.path.display()),
                );
            }
            let total: u64 = icons.iter().map(|i| i.bytes).sum();
            line(out, format_args!("{} icons, {} KB", icons.len(), total.div_ceil(1024)));
        }
    }
    Ok(report)
}

fn line(out: &mut String, text: std::fmt::Arguments<'_>) {
    // Writing to a String cannot fail.
    let _ = writeln!(out, "{text}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_all(args: &[&str]) -> Result<Command> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn set_accepts_options_in_any_order() {
        let expected = |portable, force| Command::Set {
            path: r"C:\งาน 🎨".into(),
            color: Rgb::new(0xE5, 0x39, 0x35),
            options: folder::Options { portable, force, clean: force },
        };
        assert_eq!(
            parse_all(&["set", r"C:\งาน 🎨", "--color", "#e53935"]).unwrap(),
            expected(false, false)
        );
        assert_eq!(
            parse_all(&["set", "--force", "--clean", "--color=E53935", "--portable", r"C:\งาน 🎨"])
                .unwrap(),
            expected(true, true)
        );
    }

    #[test]
    fn double_dash_allows_paths_that_look_like_options() {
        assert_eq!(
            parse_all(&["reset", "--", "--force"]).unwrap(),
            Command::Reset { path: "--force".into(), force: false }
        );
    }

    #[test]
    fn bad_usage_is_rejected() {
        for args in [
            &["paint"][..],
            &["set", "x"],
            &["set", "--color", "E53935"],
            &["set", "x", "--color"],
            &["set", "x", "--color", "red"],
            &["set", "x", "y", "--color", "E53935"],
            &["reset", "x", "--portable"],
            &["reset", "x", "--force=yes"],
            &["pick"],
            &["install-menu", "x"],
            &["update", "x"],
            &["update", "--force"],
            &["list-cache", "--purge-cache"],
        ] {
            assert!(parse_all(args).is_err(), "{args:?} should be rejected");
        }
    }

    #[test]
    fn menu_commands_parse() {
        assert_eq!(
            parse_all(&["install-menu", "--include-background"]).unwrap(),
            Command::InstallMenu {
                options: menu::Options { include_background: true, portable: false },
                accepted: false
            }
        );
        assert_eq!(
            parse_all(&["uninstall-menu", "--purge-cache"]).unwrap(),
            Command::UninstallMenu { purge_cache: true }
        );
        assert_eq!(parse_all(&["update"]).unwrap(), Command::Update { accepted: false });
        assert_eq!(parse_all(&["update", "--yes"]).unwrap(), Command::Update { accepted: true });
        assert_eq!(parse_all(&[]).unwrap(), Command::Help);
    }
}
