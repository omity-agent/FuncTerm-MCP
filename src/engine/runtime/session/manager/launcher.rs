mod process_watch;
mod spawn_builder;
mod startup;
use super::process;
use super::shell_session::ShellSession;
use crate::foundation::config::Settings;
use crate::foundation::privileges::ShellIdentity;
use crate::runtime::protocol::EnvironmentSnapshot;
use crate::runtime::session::control::Control;
use crate::runtime::session::terminal::{self, Terminal, start_reader};
use crate::runtime::temp;
use crate::shell::frame::ShellFrame;
use crate::shell::{ShellChoice, shims};
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use core::time::Duration;
use parking_lot::Mutex;
use std::path::Path;
use std::sync::OnceLock;
pub(super) struct ShellLauncher {
    settings: Settings,
    host: Arc<crate::runtime::session::Host>,
    stopping: tokio_util::sync::CancellationToken,
    generation_root: std::path::PathBuf,
    shim_dir: std::path::PathBuf,
    shim_ready: (OnceLock<()>, OnceLock<()>),
    runtime_root: std::path::PathBuf,
}
impl ShellLauncher {
    pub(super) fn new(
        settings: Settings,
        host: Arc<crate::runtime::session::Host>,
    ) -> Result<Self> {
        let root = temp::daemon_root()?;
        temp::clear_service_runtime(&root, &settings.daemon.service_name)?;
        let generation = format!("{}-{}", std::process::id(), nanoid::nanoid!());
        let generation_root =
            temp::generation_root(&root, &settings.daemon.service_name, &generation);
        let shim_dir = temp::shim_directory(&generation_root);
        Ok(Self {
            settings,
            host,
            stopping: tokio_util::sync::CancellationToken::new(),
            generation_root,
            shim_dir,
            shim_ready: (OnceLock::new(), OnceLock::new()),
            runtime_root: root,
        })
    }
    pub(super) fn cancel_startup(&self) {
        self.stopping.cancel();
    }
    pub(super) fn cleanup(&self) -> Result<()> {
        temp::clear_service_runtime(&self.runtime_root, &self.settings.daemon.service_name)
    }
    pub(super) fn launch(
        &self,
        permit: tokio::sync::OwnedSemaphorePermit,
        tab_id: &str,
        starting_directory: &Path,
        starting_shell: ShellChoice,
        load_profile: bool,
        elevated: bool,
        client_environment: EnvironmentSnapshot,
    ) -> Result<Arc<ShellSession>> {
        let launch = std::time::Instant::now();
        let startup_timeout =
            Duration::try_from_secs_f64(self.settings.shell.startup_timeout_seconds)
                .context("shell.startup_timeout_seconds must be finite and non-negative")?;
        let identity = ShellIdentity::resolve(elevated, &self.settings)?;
        let directory = temp::create_tab_directory(&self.generation_root, tab_id)?;
        let tab_root = directory.path();
        let shim_dir = self
            .shim_dir
            .join(if elevated { "elevated" } else { "normal" });
        fs_err::create_dir_all(&shim_dir)?;
        #[cfg(unix)]
        identity.prepare_workspace(
            &self.runtime_root,
            &self.generation_root,
            tab_root,
            &shim_dir,
        )?;
        let ready = if elevated {
            &self.shim_ready.1
        } else {
            &self.shim_ready.0
        };
        ready.get_or_try_init(|| shims::ensure_directory(&shim_dir))?;
        let frame = ShellFrame::root(starting_shell);
        let route = frame.route(starting_directory.to_path_buf(), None);
        let command_root = temp::tab_commands_directory(tab_root);
        fs_err::create_dir_all(&command_root)?;
        let prepared = launch.elapsed();
        let managed_environment = shims::environment(
            &self.settings,
            tab_root,
            &shim_dir,
            starting_shell,
            client_environment,
            starting_directory,
            &identity,
        )?;
        let executable = crate::foundation::filesystem::path_text(
            &managed_environment.executable,
            "executable path",
        )?;
        let resolved = launch.elapsed();
        let mut variables = managed_environment.variables;
        terminal::configure_environment(&mut variables);
        variables.push((shims::TAB_ID_ENV.into(), tab_id.into()));
        let control = Control::bind(
            route,
            &mut variables,
            &self.settings.ipc,
            Arc::clone(&self.host),
            #[cfg(unix)]
            &self.runtime_root,
            #[cfg(unix)]
            &identity,
        )?;
        let startup = frame.startup(
            starting_directory,
            tab_root,
            load_profile,
            self.settings.shell.ignore_style,
            EnvironmentSnapshot::from_variables(variables),
        )?;
        let size = self.settings.terminal.pty_size()?;
        let spawned =
            spawn_builder::launch(&executable, startup, starting_directory, &identity, size)?;
        let created = launch.elapsed();
        let process_tree = process::ProcessTree::new();
        let mut child = spawned.child;
        let retained_slave = spawned.slave;
        if let Err(error) = process_tree
            .attach(child.as_ref(), spawned.tree_killer)
            .context("failed to guard shell process tree")
        {
            process::cleanup(child.as_mut(), "unregistered shell child");
            return Err(error);
        }
        let writer = Arc::new(Mutex::new(spawned.writer));
        let screen = match Terminal::new(
            size,
            &self.settings.terminal.initial_title,
            control.hub.marker.clone(),
            identity,
            Arc::clone(&writer),
        ) {
            Ok(screen) => screen,
            Err(error) => {
                process::cleanup(child.as_mut(), "unregistered shell child");
                return Err(error);
            }
        };
        let reader_events = Arc::clone(&control.hub.changed);
        let reader_worker = match start_reader(Arc::clone(&screen), spawned.reader, move || {
            reader_events.notify(usize::MAX);
        }) {
            Ok(worker) => worker,
            Err(error) => {
                process::cleanup(child.as_mut(), "unregistered shell child");
                return Err(error).context("failed to start pty reader");
            }
        };
        let mut session = ShellSession::builder()
            .control(control)
            .writer(writer)
            .screen(screen)
            .command_root(command_root)
            .command_start_timeout(startup_timeout)
            .process_tree(process_tree)
            .child(child)
            .slave(retained_slave)
            .reader(reader_worker)
            .directory(Some(directory))
            .build();
        let _startup_master = spawned.master;
        drop(permit);
        startup::wait(&mut session, startup_timeout,&self.stopping)
            .with_context(|| {
                format!(
                    "failed to initialize {} at {executable}",
                    starting_shell.canonical_name(),
                )
            })
            .inspect_err(|_error| tracing::debug!(shim_dir = %shim_dir.display(), "shell initialization failed"))?;
        tracing::debug!(
            "FTLAUNCH {} {} {} {} {}",
            starting_shell.canonical_name(),
            prepared.as_micros(),
            resolved.checked_sub(prepared).unwrap().as_micros(),
            created.checked_sub(resolved).unwrap().as_micros(),
            launch.elapsed().checked_sub(created).unwrap().as_micros()
        );
        Ok(Arc::new(session))
    }
}
