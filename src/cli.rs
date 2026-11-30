use crate::{Cache, Client, FetchError, format_cues, parse_video_id};
use anyhow::{Context, Result};
use cli_command_kit::{
    HelpOptions, Mode,
    clap::{Arg, ArgAction, Command},
};
use std::{ffi::OsString, io::Write};
use tokio_util::sync::CancellationToken;

pub struct Runtime {
    pub cache: Cache,
    pub client: Client,
}

pub fn command() -> Command {
    Command::new("youtube-captions-dl")
        .about("Download a YouTube title and plain-text captions")
        .arg_required_else_help(true)
        .arg(
            Arg::new("version")
                .long("version")
                .short('v')
                .action(ArgAction::SetTrue)
                .help("Print the raw version"),
        )
        .arg(
            Arg::new("VIDEO")
                .help("YouTube URL or 11-character video ID; prints plain text in every mode"),
        )
        .args_conflicts_with_subcommands(true)
        .subcommand(
            Command::new("caption")
                .about("Read video captions")
                .subcommand_required(true)
                .subcommand(
                    Command::new("get")
                        .about("Download captions or use their cached copy")
                        .arg(
                            Arg::new("VIDEO")
                                .required(true)
                                .help("YouTube URL or 11-character video ID"),
                        ),
                ),
        )
}

pub fn help_options() -> HelpOptions {
    HelpOptions {
        skill: Some(
            cli_command_kit::SkillSource::new("alexgorbatchev/youtube-captions-dl", "main")
                .expect("the fixed skill source names a GitHub repository"),
        ),
        ..Default::default()
    }
}

fn warn(
    diagnostics: &mut impl Write,
    mode: Mode,
    action: &str,
    error: &anyhow::Error,
) -> Result<()> {
    writeln!(
        diagnostics,
        "{} {action} cache failed: {}",
        if mode == Mode::Agent {
            "WARN:"
        } else {
            "[WARN]"
        },
        cli_command_kit::display_message(&format!("{error:#}"))
    )?;
    Ok(())
}

async fn perform(
    matches: &cli_command_kit::clap::ArgMatches,
    root: &Command,
    output: &mut impl Write,
    diagnostics: &mut impl Write,
    mode: Mode,
    cancel: &CancellationToken,
    runtime: Option<&Runtime>,
) -> Result<()> {
    if cli_command_kit::write_completion(root, matches, output)?
        || cli_command_kit::write_skill(root, matches, &help_options(), output)?
    {
        return Ok(());
    }
    if matches.get_flag("version") {
        writeln!(output, "{}", env!("CARGO_PKG_VERSION"))?;
        return Ok(());
    }
    // The root form always prints text; `caption get` is machine readable for agents.
    let (arguments, json) = match matches.subcommand_matches("caption") {
        Some(caption) => (
            caption.subcommand_matches("get").unwrap(),
            mode == Mode::Agent,
        ),
        None => (matches, false),
    };
    let video_id = parse_video_id(arguments.get_one::<String>("VIDEO").unwrap())
        .context("parsing video URL")?;
    let video_id = video_id.as_str();
    let owned;
    let runtime = match runtime {
        Some(runtime) => runtime,
        None => {
            owned = Runtime {
                cache: Cache::new()?,
                client: Client::new()?,
            };
            &owned
        }
    };
    if cancel.is_cancelled() {
        return Err(FetchError::Cancelled.into());
    }
    let cached = match runtime.cache.load(video_id) {
        Ok(cached) => cached,
        Err(error) => {
            warn(diagnostics, mode, "reading", &error)?;
            None
        }
    };
    if cached.is_none() && !json {
        match runtime.cache.load_go_text(video_id) {
            Ok(Some(text)) => {
                write!(output, "{text}")?;
                if !text.ends_with('\n') {
                    writeln!(output)?;
                }
                return Ok(());
            }
            Ok(None) => {}
            Err(error) => warn(diagnostics, mode, "reading", &error)?,
        }
    }
    let captions = if let Some(cached) = cached {
        cached
    } else {
        let captions = runtime.client.fetch(video_id, cancel).await?;
        if cancel.is_cancelled() {
            return Err(FetchError::Cancelled.into());
        }
        if let Err(error) = runtime.cache.save(&captions) {
            warn(diagnostics, mode, "writing", &error)?;
        }
        captions
    };
    if json {
        serde_json::to_writer(
            &mut *output,
            &serde_json::json!({"video_id":captions.video_id,"title":captions.title,"language":captions.language,"generated":captions.generated,"text":format_cues(&captions.cues,None)}),
        )?;
        writeln!(output)?;
    } else {
        writeln!(
            output,
            "{}\n---\n{}",
            captions.title,
            format_cues(&captions.cues, Some(80))
        )?;
    }
    Ok(())
}

pub async fn entry(
    args: impl IntoIterator<Item = OsString>,
    output: &mut impl Write,
    diagnostics: &mut impl Write,
    mode: Mode,
    cancel: &CancellationToken,
    runtime: Option<&Runtime>,
) -> u8 {
    let mut root = cli_command_kit::setup(command(), mode, &help_options())
        .expect("valid static command tree");
    let result = match root.try_get_matches_from_mut(args) {
        Ok(matches) => perform(&matches, &root, output, diagnostics, mode, cancel, runtime).await,
        Err(error) if !error.use_stderr() => output
            .write_all(error.to_string().as_bytes())
            .map_err(Into::into),
        Err(error) => {
            let _ = write!(
                diagnostics,
                "{}",
                cli_command_kit::display_message(&error.to_string())
            );
            return 2;
        }
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(
                diagnostics,
                "{} {}",
                if mode == Mode::Agent {
                    "ERR:"
                } else {
                    "[ERROR]"
                },
                cli_command_kit::display_message(&format!("{error:#}"))
            );
            if matches!(
                error.downcast_ref::<FetchError>(),
                Some(FetchError::Cancelled)
            ) || matches!(
                error.downcast_ref::<cli_deps::Error>(),
                Some(cli_deps::Error::Cancelled)
            ) {
                130
            } else {
                1
            }
        }
    }
}
