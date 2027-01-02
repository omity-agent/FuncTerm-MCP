use super::{
    ShellSession, process,
    process_watch::{monitor_child, start_reader},
    spawn_builder,
    startup::PendingShell,
};
use crate::foundation::{config::Settings, privileges::ShellIdentity, workspace};
use crate::runtime::protocol::{EnvironmentSnapshot, RuntimeFailure, TabSpec};
use crate::session::control::Control;
use crate::shell::frame::ShellFrame;
use crate::shell::{ShellChoice, shims};
use crate::terminal::{self, Terminal};
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use core::time::Duration;
use parking_lot::Mutex;
pub(in crate::session) struct ShellLauncher {
    settings: Settings,
    host: Arc<crate::session::Host>,
    generation_root: std::path::PathBuf,
    shim_dir: std::path::PathBuf,
    normal: shims::Installation,
    elevated: shims::Installation,
    runtime_root: std::path::PathBuf,
}
impl ShellLauncher {
    pub(in crate::session) fn new(
        settings: Settings,
        host: Arc<crate::session::Host>,
    ) -> Result<Self> {
        let root = workspace::daemon_root()?;
        workspace::clear_service_runtime(&root, &settings.daemon.service_name)?;
        let generation = format!("{}-{}", std::process::id(), nanoid::nanoid!());
        let generation_root =
            workspace::generation_root(&root, &settings.daemon.service_name, &generation);
        let shim_dir = workspace::shim_directory(&generation_root);
        Ok(Self {
            settings,
            host,
            generation_root,
            shim_dir,
            normal: shims::Installation::default(),
            elevated: shims::Installation::default(),
            runtime_root: root,
        })
    }
    pub(in crate::session) fn cleanup(&self) -> Result<()> {
        workspace::clear_service_runtime(&self.runtime_root, &self.settings.daemon.service_name)
    }
    pub(in crate::session) fn default_shell(
        &self,
        spec: &TabSpec,
    ) -> Result<(ShellChoice, ShellIdentity)> {
        let identity = ShellIdentity::resolve(spec.elevated, &self.settings)?;
        let choice = ShellChoice::device_default(
            #[cfg(windows)]
            &spec.environment,
            #[cfg(unix)]
            &identity,
        )
        .context(RuntimeFailure::DefaultShell)?;
        Ok((choice, identity))
    }
    pub(in crate::session) fn launch(
        &self,
        tab_id: &str,
        spec: TabSpec,
        starting_shell: ShellChoice,
        resolved_identity: Option<ShellIdentity>,
    ) -> Result<PendingShell> {
        let TabSpec {
            starting_directory: requested_directory,
            starting_shell: _,
            load_profile,
            elevated,
            environment: client_environment,
        } = spec;
        let starting_directory = requested_directory.resolve(&client_environment)?;
        let launch = std::time::Instant::now();
        let startup_timeout =
            Duration::try_from_secs_f64(self.settings.shell.startup_timeout_seconds)
                .context("shell.startup_timeout_seconds must be finite and non-negative")?;
        let identity = match resolved_identity {
            Some(account) => account,
            None => ShellIdentity::resolve(elevated, &self.settings)?,
        };
        let directory = workspace::create_tab_directory(&self.generation_root, tab_id)?;
        let tab_root = directory.path();
        let shim_dir = self
            .shim_dir
            .join(if elevated { "elevated" } else { "normal" });
        #[cfg(unix)]
        fs_err::create_dir_all(&shim_dir)?;
        #[cfg(unix)]
        identity.prepare_workspace(
            &self.runtime_root,
            &self.generation_root,
            tab_root,
            &shim_dir,
        )?;
        let frame = ShellFrame::root(starting_shell);
        let route = frame.route(starting_directory.clone());
        let command_root = workspace::tab_commands_directory(tab_root);
        fs_err::create_dir_all(&command_root)?;
        let prepared = launch.elapsed();
        let managed_environment = shims::environment(
            &self.settings,
            tab_root,
            &shim_dir,
            starting_shell,
            client_environment,
            &starting_directory,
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
        let prompt_marker = nanoid::nanoid!().to_string();
        variables.push((shims::MARKER_ENV.into(), prompt_marker.clone().into()));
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
            &starting_directory,
            tab_root,
            load_profile,
            self.settings.shell.ignore_style,
            EnvironmentSnapshot::from_variables(variables),
        )?;
        let installation = if elevated {
            &self.elevated
        } else {
            &self.normal
        };
        installation.ensure(&shim_dir)?;
        let size = self.settings.terminal.pty_size()?;
        let spawned =
            spawn_builder::launch(&executable, startup, &starting_directory, &identity, size)?;
        let created = launch.elapsed();
        let pending = process::guard(spawned.child);
        let process_tree = process::ProcessTree::attach(pending.as_ref(), spawned.tree_killer)
            .context("failed to guard shell process tree")?;
        let writer = Arc::new(Mutex::new(spawned.writer));
        let screen = Terminal::new(
            size,
            &self.settings.terminal.initial_title,
            prompt_marker,
            identity,
            Arc::clone(&writer),
        )?;
        let exited = tokio_util::sync::CancellationToken::new();
        let reader_exit = exited.clone();
        let reader_worker = start_reader(Arc::clone(&screen), spawned.reader, move || {
            reader_exit.cancel();
        })
        .context("failed to start pty reader")?;
        let mut session = ShellSession::builder()
            .control(control)
            .writer(writer)
            .screen(screen)
            .command_root(command_root)
            .command_start_timeout(startup_timeout)
            .process_tree(process_tree)
            .child(scopeguard::ScopeGuard::into_inner(pending))
            .slave(spawned.slave)
            .reader(reader_worker)
            .directory(Some(directory))
            .build();
        monitor_child(
            session.child.get_mut().as_ref(),
            exited.clone(),
            Arc::clone(&session.screen),
        )?;
        Ok(PendingShell {
            master: spawned.master,
            session,
            exited,
            executable,
            shell: starting_shell,
            shim_dir,
            launch,
            prepared,
            resolved,
            created,
        })
    }
}
