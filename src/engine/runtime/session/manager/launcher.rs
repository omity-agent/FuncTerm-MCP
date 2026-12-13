mod process_watch;
mod spawn_builder;
mod startup;
use super::process;
use super::shell_session::ShellSession;
use crate::foundation::config::Settings;
use crate::foundation::contract::RELEASED_FILE;
use crate::foundation::privileges::ShellIdentity;
use crate::runtime::protocol::EnvironmentSnapshot;
use crate::runtime::session::observation::PathWatch;
use crate::runtime::session::terminal::{Terminal, start_reader};
use crate::runtime::temp;
use crate::shell::frame::{ACTIVE_ROUTE_FILE, READY_FILE, ShellFrame};
use crate::shell::{ShellChoice, shims};
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use core::time::Duration;
use notify::RecursiveMode;
use parking_lot::Mutex;
use portable_pty::PtySize;
use std::path::Path;
use std::sync::OnceLock;
pub(super) struct ShellLauncher {
    settings: Settings,
    stopping: tokio_util::sync::CancellationToken,
    generation_root: std::path::PathBuf,
    shim_dir: std::path::PathBuf,
    shim_ready: (OnceLock<()>, OnceLock<()>),
    runtime_root: std::path::PathBuf,
}
impl ShellLauncher {
    pub(super) fn new(settings: Settings) -> Result<Self> {
        let root = temp::daemon_root()?;
        temp::clear_service_runtime(&root, &settings.daemon_service_name)?;
        let generation = format!("{}-{}", std::process::id(), nanoid::nanoid!());
        let generation_root =
            temp::generation_root(&root, &settings.daemon_service_name, &generation);
        let shim_dir = temp::shim_directory(&generation_root);
        Ok(Self {
            settings,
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
        temp::clear_service_runtime(&self.runtime_root, &self.settings.daemon_service_name)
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
        let startup_timeout =
            Duration::try_from_secs_f64(self.settings.shell_startup_timeout_seconds)
                .context("shell_startup_timeout_seconds must be finite and non-negative")?;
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
        let tab_state = frame.state_directory(tab_root);
        let route = frame.route(starting_directory.to_path_buf(), None);
        let command_root = temp::tab_commands_directory(tab_root);
        route.publish(tab_root)?;
        fs_err::create_dir_all(&command_root)?;
        let mut workspace_watch =
            PathWatch::new(&command_root, RecursiveMode::Recursive, |event| {
                event.paths.iter().any(|path| {
                    path.file_name().is_some_and(|name| {
                        name == RELEASED_FILE || name == ACTIVE_ROUTE_FILE || name == READY_FILE
                    })
                })
            })?;
        workspace_watch.watch(&tab_state, RecursiveMode::NonRecursive)?;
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
        let mut variables = managed_environment.variables;
        variables.push((shims::TAB_ID_ENV.into(), tab_id.into()));
        let startup = frame.startup(
            starting_directory,
            tab_root,
            load_profile,
            self.settings.shell_ignore_style,
            EnvironmentSnapshot::from_variables(variables),
        )?;
        let size = PtySize {
            rows: self.settings.terminal_rows,
            cols: self.settings.terminal_cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        let ready_file = startup.ready_file.clone();
        let spawned =
            spawn_builder::launch(&executable, startup, starting_directory, &identity, size)?;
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
            &self.settings.terminal_model_title,
            Arc::clone(&writer),
        ) {
            Ok(screen) => screen,
            Err(error) => {
                process::cleanup(child.as_mut(), "unregistered shell child");
                return Err(error);
            }
        };
        let reader_events = workspace_watch.events();
        let reader_worker = match start_reader(Arc::clone(&screen), spawned.reader, move || {
            reader_events.notify();
        }) {
            Ok(worker) => worker,
            Err(error) => {
                process::cleanup(child.as_mut(), "unregistered shell child");
                return Err(error).context("failed to start pty reader");
            }
        };
        let mut session = ShellSession::builder()
            .route(route)
            .cwd(starting_directory.to_path_buf())
            .writer(writer)
            .screen(screen)
            .command_root(command_root)
            .workspace_watch(workspace_watch)
            .tab_root(tab_root.to_path_buf())
            .command_start_timeout(startup_timeout)
            .process_tree(process_tree)
            .child(child)
            .slave(retained_slave)
            .reader(reader_worker)
            .directory(Some(directory))
            .build();
        let _startup_master = spawned.master;
        drop(permit);
        startup::wait(&mut session, &ready_file, startup_timeout,&self.stopping)
            .with_context(|| {
                format!(
                    "failed to initialize {} at {executable}",
                    starting_shell.canonical_name(),
                )
            })
            .inspect_err(|_error| tracing::debug!(shim_dir = %shim_dir.display(), "shell initialization failed"))?;
        Ok(Arc::new(session))
    }
}
