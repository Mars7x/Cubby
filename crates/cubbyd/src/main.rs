//! The `cubbyd` binary: finds its folders, binds the socket and serves until
//! it is told to stop.

use cubbyd::{Jobs, Library, Paths, Service, ServiceStates, StoredPreferences};
use std::process::ExitCode;
use tokio::signal::unix::{SignalKind, signal};

fn main() -> ExitCode {
    // First, before any thread starts (tokio's included): when cubbyd runs
    // as one of Skaera's sandboxed picture decoders, this decodes and never
    // returns. The daemon decodes the untrusted pictures it reads (icons
    // inside games' programs, downloaded covers) through those workers.
    skaera_decode::sandbox::dispatch();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("cubbyd: couldn't start its runtime: {err}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("cubbyd: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let Paths { socket, folders } = Paths::from_env()?;
    let library = Library::open(&folders.data).map_err(|err| {
        format!(
            "couldn't open the library in {}: {err}",
            folders.data.display()
        )
    })?;
    let jobs = Jobs::open(&folders.state).map_err(|err| {
        format!(
            "couldn't open the queue in {}: {err}",
            folders.state.display()
        )
    })?;
    let preferences = StoredPreferences::open(&folders.config).map_err(|err| {
        format!(
            "couldn't open preferences in {}: {err}",
            folders.config.display()
        )
    })?;
    // The keyring blocks; open the account off the async threads.
    let kept = folders.clone();
    let services = tokio::task::spawn_blocking(move || ServiceStates::open(&kept))
        .await
        .map_err(|err| err.to_string())?
        .map_err(|err| {
            format!(
                "couldn't open the game services' accounts in {}: {err}",
                folders.data.display()
            )
        })?;
    let listener = cubbyd::bind(&socket).map_err(|err| err.to_string())?;
    eprintln!("cubbyd: listening on {}", socket.display());

    let service = Service::new(library, jobs, preferences)
        .with_services(services)
        .with_folders(folders)
        .shared();
    let mut terminate = signal(SignalKind::terminate()).map_err(|err| err.to_string())?;
    let shutdown = {
        let service = service.clone();
        async move {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
                () = service.stepped_aside() => eprintln!("cubbyd: making way for a newer one"),
                () = service.idle_for_long() => eprintln!("cubbyd: nothing to do, so stopping"),
            }
        }
    };
    cubbyd::start_services(service.clone());
    cubbyd::start_installs(service.clone());
    cubbyd::start_save_finder(service.clone());
    cubbyd::start_save_retries(service.clone());
    cubbyd::start_runner_refresh(service.clone());
    cubbyd::start_anti_cheat(service.clone());
    cubbyd::start_local_art(service.clone());
    let served = cubbyd::serve(listener, service.clone(), shutdown).await;
    let _ = tokio::task::spawn_blocking(move || service.shut_down()).await;
    // Best effort: a stale socket is replaced on the next start anyway.
    let _ = std::fs::remove_file(&socket);
    served.map_err(|err| format!("stopped listening: {err}"))
}
