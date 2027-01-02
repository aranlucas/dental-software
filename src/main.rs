use std::{ffi::OsString, net::SocketAddr, path::Path, process::ExitCode};

const USAGE: &str = "enamel [--demo]
enamel --verify-backup BACKUP.sqlite3[.age] [--passphrase-stdin]
ENAMEL_DB=new.sqlite3 enamel --restore-backup BACKUP.sqlite3[.age] [--passphrase-stdin]

Protected copies prompt in the terminal. For a non-interactive check, use
--passphrase-stdin with one line from a pipe. Keep secrets out of arguments.

Verification and recovery exit without starting a server. Recovery requires
an unused destination. Use standalone Enamel exports and fictional data only.";

fn recovery(args: &[OsString]) -> Result<(), String> {
    let piped = args.len() == 3 && args[2] == "--passphrase-stdin";
    if args.len() != 2 && !piped {
        return Err(USAGE.into());
    }
    let source = Path::new(&args[1]);
    let key = if enamel::recovery::protected_backup(source)? {
        use std::io::{BufRead, IsTerminal, Read};
        let value = if piped {
            let input = std::io::stdin();
            if input.is_terminal() {
                return Err("Omit --passphrase-stdin to use the hidden terminal prompt.".into());
            }
            let mut value = String::new();
            input
                .lock()
                .take(1027)
                .read_line(&mut value)
                .map_err(|_| "Cannot read passphrase from standard input.")?;
            if value.ends_with('\n') {
                value.pop();
                if value.ends_with('\r') {
                    value.pop();
                }
            }
            value
        } else {
            rpassword::prompt_password("Backup passphrase: ").map_err(|_|"Unable to read the backup passphrase. Use a terminal or --passphrase-stdin with a pipe.")?
        };
        if value.is_empty() || value.len() > 1024 || value.chars().any(char::is_control) {
            return Err("Enter a valid backup passphrase.".into());
        }
        Some(age::secrecy::SecretString::from(value))
    } else if piped {
        return Err("Passphrase input requires a protected Enamel backup.".into());
    } else {
        None
    };
    let result = if args[0] == "--verify-backup" {
        enamel::recovery::verify_with_key(source, key)?
    } else {
        let file = std::env::var_os("ENAMEL_DB")
            .ok_or("Set ENAMEL_DB to a new database path before restoring.")?;
        enamel::recovery::restore_with_key(source, Path::new(&file), key)?
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?
    );
    Ok(())
}
#[tokio::main]
async fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    match args.first() {
        Some(flag) if flag == "--verify-backup" || flag == "--restore-backup" => {
            return match recovery(&args) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            };
        }
        Some(flag) if flag == "--help" || flag == "-h" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some(flag) if flag != "--demo" || args.len() != 1 => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
        _ => {}
    }
    let path = std::env::var_os("ENAMEL_DB").unwrap_or_else(|| "data/enamel.sqlite3".into());
    let demo = !args.is_empty();
    let port = match std::env::var("ENAMEL_PORT") {
        Ok(value) => value.parse::<u16>().expect("ENAMEL_PORT must be 0–65535"),
        Err(std::env::VarError::NotPresent) => enamel::DEFAULT_PORT,
        Err(error) => panic!("Read ENAMEL_PORT: {error}"),
    };
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))
        .await
        .unwrap_or_else(|error| panic!("Bind port {port}: {error}"));
    // Port 0 asks the system for a free port, so trust the port that was actually bound.
    let addr = listener.local_addr().expect("Read listener address");
    let app = enamel::open_app_on_port(Path::new(&path), demo, addr.port())
        .expect("Open practice database");
    println!("Enamel development app: http://{addr} (local only)");
    axum::serve(listener, app).await.expect("Serve app");
    ExitCode::SUCCESS
}
